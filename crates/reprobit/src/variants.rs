//! `rbit variants`: a search over source rewrites of one function. An add-on listed
//! under `hooks.variants` proposes whole-source rewrites; the engine compiles each
//! through the step's own compiler, scores it against the reference object, and
//! reports the first whose function bytes equal the reference's. The engine knows no
//! compiler: the add-on decides which spellings and declaration orders are worth
//! trying, and the order it lists them in is the order they run.
//!
//! When a round ends without a match, the nearest variant becomes the base of the
//! next round, so a win that needs two spellings is reachable. Nothing is saved: the
//! rewrites go under the project's state directory, and the project's source stays.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::addon::{Judge, Proposer};
use crate::binary::Function;
use crate::decode::Isa;
use crate::grind::reference_of;
use crate::limits::{Limits, Meter, Stop};
use crate::permute::{compile, source_of};
use crate::project::Loaded;
use crate::score::Scored;
use crate::{binary, ui};

/// What `rbit variants` searches.
#[derive(Debug)]
pub(crate) struct Request<'a> {
    pub(crate) step: &'a str,
    pub(crate) symbol: &'a str,
    pub(crate) reference_object: Option<&'a Path>,
    /// Most calls of the hook; each after the first starts from the nearest variant so far.
    pub(crate) rounds: usize,
    pub(crate) limits: Limits,
}

/// One compile of the search.
#[derive(Debug, Serialize)]
pub(crate) struct Trial {
    /// The add-on's label; `None` for the step's source as it is.
    pub(crate) name: Option<String>,
    /// The function's distance from the reference; `None` when it did not build.
    pub(crate) distance: Option<u64>,
    /// Why the compile failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// A variant whose rebuild matches the reference.
#[derive(Debug, Serialize)]
pub(crate) struct Found {
    pub(crate) name: String,
    /// The rewritten source, under the project's state directory.
    pub(crate) path: PathBuf,
}

/// What a search found.
#[derive(Debug, Serialize)]
pub(crate) struct Outcome {
    pub(crate) step: String,
    pub(crate) symbol: String,
    /// Compiles run, the step as it is included.
    pub(crate) tried: usize,
    /// Whether the step already matches, so nothing was proposed.
    pub(crate) already_matches: bool,
    /// The lowest distance any trial reached.
    pub(crate) best: Option<u64>,
    pub(crate) found: Option<Found>,
    pub(crate) trials: Vec<Trial>,
    /// Why the search ended without a match; `None` when it found one or already matched.
    pub(crate) stop: Option<Stop>,
    pub(crate) limits: Limits,
}

impl Outcome {
    /// The state before any variant: the step's own compile counted, no stop yet reached.
    fn start(request: &Request<'_>) -> Self {
        Self {
            step: request.step.into(),
            symbol: request.symbol.into(),
            tried: 1,
            already_matches: false,
            best: None,
            found: None,
            trials: Vec::new(),
            stop: Some(Stop::Exhausted),
            limits: request.limits,
        }
    }
}

/// The nearest variant of a round, which seeds the next.
struct Nearest {
    distance: u64,
    source: Vec<u8>,
}

/// `built`, a compiled candidate or why it failed, as its distance the way the score hook
/// measures it, its error, and whether its function bytes equal `wanted` with no verdict hook
/// demoting it.
fn grade(
    judge: &Judge,
    reference: &[u8],
    wanted: &Function,
    built: Result<Vec<u8>>,
    symbol: &str,
    isa: Option<Isa>,
) -> (Option<u64>, Option<String>, bool) {
    let graded = built.and_then(|built| {
        let graded = judge.grade(reference, &built, symbol, isa)?;
        let same = binary::function(&built, symbol).is_ok_and(|got| got == *wanted);
        Ok((graded, same))
    });
    match graded {
        Ok((graded, same)) => (
            graded.as_ref().map(Scored::ranking),
            None,
            same && graded.as_ref().is_some_and(Scored::matched),
        ),
        Err(error) => (None, Some(format!("{error:#}")), false),
    }
}

/// Compiles the step as it is, then the add-on's variants round by round, within
/// `request.limits`, until one makes the function match the reference.
///
/// # Errors
///
/// When the project lists no variants add-on or one fails, the reference or its
/// function cannot be read, or the step as it is does not compile.
pub(crate) fn search(loaded: &Loaded, request: &Request<'_>) -> Result<Outcome> {
    let step = loaded.step(request.step)?;
    let reference_object = reference_of(step, request.reference_object)?;
    let reference = fs::read(loaded.root.join(reference_object))
        .with_context(|| format!("cannot read {}", reference_object.display()))?;
    let wanted = binary::function(&reference, request.symbol).context("in the reference object")?;
    let input = source_of(step)?;
    let source_path = loaded.root.join(input.trim_start_matches("source/"));
    let proposer = Proposer::open(loaded)?;
    let judge = Judge::open(loaded)?;
    let root = loaded.state().join("variants");
    let dir = root.join(file_stem(request.symbol));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let compile_root = root.join("check");
    let extension = source_path
        .extension()
        .map_or_else(String::new, |ext| format!(".{}", ext.to_string_lossy()));
    let isa = step.isa();
    let attempt = |candidate: Option<&Path>| {
        let built = compile(loaded, request.step, candidate, &compile_root);
        grade(&judge, &reference, &wanted, built, request.symbol, isa)
    };

    let mut outcome = Outcome::start(request);
    let base =
        fs::read(&source_path).with_context(|| format!("cannot read {}", source_path.display()))?;
    ui::note("[1] the step as it is");
    let (distance, error, matched) = attempt(None);
    if let Some(error) = error {
        anyhow::bail!("the step as it is does not compile: {error}");
    }
    outcome.trials.push(Trial {
        name: None,
        distance,
        error: None,
    });
    outcome.best = distance;
    if matched {
        outcome.already_matches = true;
        outcome.stop = None;
        return Ok(outcome);
    }
    let mut meter = Meter::new(request.limits);
    if let Some(stop) = meter.record(distance) {
        outcome.stop = Some(stop);
        return Ok(outcome);
    }
    let mut seen: HashSet<Vec<u8>> = HashSet::from([base.clone()]);
    let mut current = (base, distance);
    for _ in 0..request.rounds {
        let mut nearest: Option<Nearest> = None;
        for variant in proposer.propose(&current.0, request.symbol)? {
            if !seen.insert(variant.source.clone()) {
                continue;
            }
            outcome.tried += 1;
            let file = format!(
                "{:03}-{}{extension}",
                outcome.tried,
                file_stem(&variant.name)
            );
            let path = dir.join(file);
            fs::write(&path, &variant.source)
                .with_context(|| format!("cannot write {}", path.display()))?;
            ui::note(&format!("[{}] {}", outcome.tried, variant.name));
            let (distance, error, matched) = attempt(Some(&path));
            record(
                &mut outcome,
                &mut nearest,
                &variant.name,
                &variant.source,
                (distance, error),
            );
            if matched {
                outcome.found = Some(Found {
                    name: variant.name,
                    path,
                });
                outcome.stop = None;
                return Ok(outcome);
            }
            if let Some(stop) = meter.record(distance) {
                outcome.stop = Some(stop);
                return Ok(outcome);
            }
        }
        match nearest {
            Some(near) if current.1.is_none_or(|distance| near.distance < distance) => {
                current = (near.source, Some(near.distance));
            }
            _ => break,
        }
    }
    Ok(outcome)
}

/// Logs one variant's compile in `outcome` and keeps it as `nearest` when it is closest so far.
fn record(
    outcome: &mut Outcome,
    nearest: &mut Option<Nearest>,
    name: &str,
    source: &[u8],
    (distance, error): (Option<u64>, Option<String>),
) {
    outcome.trials.push(Trial {
        name: Some(name.to_owned()),
        distance,
        error,
    });
    let Some(distance) = distance else { return };
    outcome.best = Some(outcome.best.map_or(distance, |best| best.min(distance)));
    if nearest.as_ref().is_none_or(|near| distance < near.distance) {
        *nearest = Some(Nearest {
            distance,
            source: source.to_vec(),
        });
    }
}

/// `text` as a file-name stem: ASCII letters, digits, `-` and `_`, the rest `_`.
fn file_stem(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
