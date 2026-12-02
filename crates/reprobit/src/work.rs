//! The work log: each attempt a worker made at a function, one JSON object per line of
//! `<state>/work/attempts.jsonl`, so budgets hold across workers and runs. `rbit clean`
//! without `--all` keeps it, since a budget spent stays spent.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

/// Attempts a function gets before triage stops offering it.
pub(crate) const ATTEMPTS: usize = 25;

/// The log under a project's state directory.
pub(crate) fn log(state: &Path) -> PathBuf {
    state.join("work").join("attempts.jsonl")
}

/// The fields every attempt line carries.
#[derive(Deserialize)]
struct Line {
    unit: String,
    name: String,
}

/// Attempts logged per `(unit, name)`; an absent log holds none.
pub(crate) fn attempts(state: &Path) -> Result<HashMap<(String, String), usize>> {
    let path = log(state);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut counts = HashMap::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let line: Line = serde_json::from_str(line)
            .with_context(|| format!("{} line {} is invalid", path.display(), number + 1))?;
        *counts.entry((line.unit, line.name)).or_default() += 1;
    }
    Ok(counts)
}
