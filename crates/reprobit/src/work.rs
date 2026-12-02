//! The work log and claims. Each attempt a worker made at a function is one JSON object per
//! line of `<state>/work/attempts.jsonl`, so budgets hold across workers and runs. A claim is
//! `<state>/work/claims/<function>/<n>`, created only if absent, so two workers claiming at
//! once never both get it. `rbit clean` without `--all` keeps both, since a budget spent
//! stays spent.

use std::collections::HashMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::digest;
use crate::limits::Limits;

/// Attempts a function gets before triage stops offering it.
pub(crate) const ATTEMPTS: usize = 25;

/// Attempts in a row that may fail to lower a function's best distance before it stops,
/// as `fnscore.py` stops (MATCH-2).
pub(crate) const STALL: usize = 8;

/// Seconds a claim holds before another worker may take the function.
pub(crate) const TIMEOUT: u64 = 1800;

/// The log under a project's state directory.
pub(crate) fn log(state: &Path) -> PathBuf {
    state.join("work").join("attempts.jsonl")
}

/// A function as the log and claims key it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Key {
    pub(crate) unit: String,
    pub(crate) name: String,
}

/// Every logged line, by function, each kept whole so a worker sees what earlier ones tried.
pub(crate) fn attempts(state: &Path) -> Result<HashMap<Key, Vec<Value>>> {
    let path = log(state);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut lines: HashMap<Key, Vec<Value>> = HashMap::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let invalid = || format!("{} line {} is invalid", path.display(), number + 1);
        let value: Value = serde_json::from_str(line).with_context(invalid)?;
        let key: Key = serde_json::from_value(value.clone()).with_context(invalid)?;
        lines.entry(key).or_default().push(value);
    }
    Ok(lines)
}

/// Appends `line` to the log in one write, so lines from parallel workers do not interleave.
pub(crate) fn append(state: &Path, line: &Value) -> Result<()> {
    let path = log(state);
    fs::create_dir_all(path.parent().context("log directory")?)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    file.write_all(format!("{line}\n").as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// How many attempts in a row, after the best one, failed to lower the best distance.
/// Lines without a distance count as no better.
pub(crate) fn stalled(lines: &[Value]) -> usize {
    let mut best = u64::MAX;
    let mut since = 0;
    for distance in lines.iter().map(|line| line["distance"].as_u64()) {
        match distance {
            Some(distance) if distance < best => {
                best = distance;
                since = 0;
            }
            _ => since += 1,
        }
    }
    since
}

/// Where a submitted source with SHA-256 `hash` is kept.
pub(crate) fn kept(state: &Path, hash: &str) -> PathBuf {
    state.join("work").join("sources").join(hash)
}

/// Keeps a submitted source under its SHA-256 `hash`, so a later worker can start from it.
pub(crate) fn keep(state: &Path, hash: &str, text: &[u8]) -> Result<()> {
    let path = kept(state, hash);
    fs::create_dir_all(path.parent().context("sources directory")?)?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))
}

/// Seconds since the Unix epoch.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// One claim on a function.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Claim {
    #[serde(flatten)]
    pub(crate) key: Key,
    /// The Unix time after which another worker may take the function.
    pub(crate) expires: u64,
    /// Attempts the function may have logged before a submission stops.
    #[serde(default = "attempts_default")]
    pub(crate) attempts: usize,
    /// Attempts in a row without a lower distance before a submission stops.
    #[serde(default = "stall_default")]
    pub(crate) stall: usize,
}

/// The limit of a claim written before claims carried their own.
const fn attempts_default() -> usize {
    ATTEMPTS
}

/// The stall of a claim written before claims carried their own.
const fn stall_default() -> usize {
    STALL
}

/// The directory holding `key`'s claims.
fn claims(state: &Path, key: &Key) -> PathBuf {
    let id = digest::bytes(format!("{}\t{}", key.unit, key.name).as_bytes());
    state.join("work").join("claims").join(&id[..16])
}

/// The newest claim number for `key`, and whether it still holds.
fn newest(dir: &Path) -> Result<Option<(u64, bool)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", dir.display())),
    };
    let mut newest = None;
    for entry in entries {
        let name = entry?.file_name();
        if let Some(number) = name.to_str().and_then(|name| name.parse::<u64>().ok()) {
            newest = newest.max(Some(number));
        }
    }
    let Some(number) = newest else {
        return Ok(None);
    };
    let held = !dir.join(format!("{number}.closed")).exists() && {
        let claim: Claim = read(&dir.join(number.to_string()))?;
        claim.expires > now()
    };
    Ok(Some((number, held)))
}

fn read(path: &Path) -> Result<Claim> {
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("{} is invalid", path.display()))
}

/// Claims `key` for `limits.timeout` seconds, with its attempt and stall limits, returning
/// its id, or `None` when a live claim holds it or another worker took it first.
pub(crate) fn take(state: &Path, key: &Key, limits: Limits) -> Result<Option<String>> {
    let dir = claims(state, key);
    let number = match newest(&dir)? {
        Some((_, true)) => return Ok(None),
        Some((number, false)) => number + 1,
        None => 1,
    };
    fs::create_dir_all(&dir)?;
    let path = dir.join(number.to_string());
    let claim = Claim {
        key: key.clone(),
        expires: now().saturating_add(limits.timeout),
        attempts: limits.attempts,
        stall: limits.stall,
    };
    // Written whole beside it, then linked into place: the link fails when another worker
    // took the number first, and a reader never sees a half-written claim.
    let draft = dir.join(format!(".{number}.{}", std::process::id()));
    fs::write(&draft, serde_json::to_string(&claim)?)
        .with_context(|| format!("cannot write {}", draft.display()))?;
    let linked = fs::hard_link(&draft, &path);
    fs::remove_file(&draft).with_context(|| format!("cannot remove {}", draft.display()))?;
    match linked {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot write {}", path.display()));
        }
    }
    let hash = dir
        .file_name()
        .and_then(|name| name.to_str())
        .context("claim directory")?;
    Ok(Some(format!("{hash}-{number}")))
}

/// The claim `id` names, and whether it is still open (not closed by a match or a stop).
pub(crate) fn find(state: &Path, id: &str) -> Result<(Claim, bool)> {
    let usage = || {
        anyhow::Error::new(crate::failure::Usage(format!(
            "no claim {id}; `rbit claim` returns one"
        )))
    };
    let (hash, number) = id.rsplit_once('-').ok_or_else(usage)?;
    if hash.len() != 16
        || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        || number.parse::<u64>().is_err()
    {
        return Err(usage());
    }
    let dir = state.join("work").join("claims").join(hash);
    let path = dir.join(number);
    if !path.exists() {
        return Err(usage());
    }
    let open = !dir.join(format!("{number}.closed")).exists();
    Ok((read(&path)?, open))
}

/// Closes claim `id`, after a match or a stop.
pub(crate) fn close(state: &Path, id: &str) -> Result<()> {
    let (hash, number) = id.rsplit_once('-').context("claim id")?;
    let path = state
        .join("work")
        .join("claims")
        .join(hash)
        .join(format!("{number}.closed"));
    fs::write(&path, "").with_context(|| format!("cannot write {}", path.display()))
}

/// Whether a live claim holds `key`.
pub(crate) fn held(state: &Path, key: &Key) -> Result<bool> {
    Ok(matches!(newest(&claims(state, key))?, Some((_, true))))
}
