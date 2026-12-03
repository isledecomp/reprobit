//! `rbit flags`: a sweep of one compile step's flags, one change per trial. It
//! drops each flag the step passes, then adds each candidate, and reports the
//! first change that makes one function match. New flags recompile every
//! function in the unit, so `--accept` saves the change only when the whole
//! unit keeps its matches.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::grind::reference_of;
use crate::limits::{Limits, Meter, Stop};
use crate::project::Loaded;
use crate::{accept, binary, build, score, ui};

/// Candidates for compilers that spell flags with `-`, such as GCC and its descendants.
const DASH: &[&str] = &[
    "-O0",
    "-O1",
    "-O2",
    "-O3",
    "-Os",
    "-fomit-frame-pointer",
    "-fno-omit-frame-pointer",
    "-fno-inline",
    "-finline-functions",
    "-fno-strict-aliasing",
    "-fno-schedule-insns",
    "-fno-schedule-insns2",
    "-g",
];

/// Candidates for compilers that spell flags with `/`, such as MSVC.
const SLASH: &[&str] = &[
    "/Od", "/O1", "/O2", "/Ox", "/Os", "/Ot", "/Oy", "/Oy-", "/Ob0", "/Ob1", "/Ob2", "/Gs", "/G5",
    "/G6", "/GX", "/Gy", "/Gf", "/Zi",
];

/// Flags whose next argument is a path, so dropping them alone only breaks the build.
const PAIRED: &[&str] = &["-c", "/c", "-o", "-include", "-I", "-isystem", "/I", "/FI"];

/// One change to a step's flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Change {
    Remove(String),
    Add(String),
}

/// One compile of the sweep.
#[derive(Debug, Serialize)]
pub(crate) struct Trial {
    /// `None` for the step as it is.
    pub(crate) change: Option<Change>,
    /// The function's distance from the reference; `None` when it did not build.
    pub(crate) distance: Option<u64>,
    /// Why the compile failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// What a sweep found.
#[derive(Debug, Serialize)]
pub(crate) struct Outcome {
    pub(crate) step: String,
    pub(crate) symbol: String,
    /// Compiles run, the step as it is included.
    pub(crate) tried: usize,
    /// Whether the step already matches without a change.
    pub(crate) already_matches: bool,
    /// The first change that makes the function match.
    pub(crate) found: Option<Change>,
    pub(crate) trials: Vec<Trial>,
    /// Whether `found` was written to the step's `args` in `reprobit.toml`.
    pub(crate) accepted: bool,
    /// Functions of the unit that matched before and would not with `found`, which
    /// refuse an accept.
    pub(crate) regressed: Vec<String>,
    /// Why the sweep ended without a match; `None` when it found one.
    pub(crate) stop: Option<Stop>,
    pub(crate) limits: Limits,
}

/// What `rbit flags` sweeps.
#[derive(Debug)]
pub(crate) struct Sweep<'a> {
    pub(crate) step: &'a str,
    pub(crate) symbol: &'a str,
    pub(crate) reference_object: Option<&'a Path>,
    /// Flags to try adding; empty for the built-in list for the step's flag style.
    pub(crate) candidates: &'a [String],
    pub(crate) limits: Limits,
    /// Save a found change when the unit keeps its matches.
    pub(crate) accept: bool,
}

/// The changes to try on `args`: each removable flag dropped, then each candidate
/// the step does not already pass, added before the arguments.
pub(crate) fn changes(args: &[String], candidates: &[String]) -> Vec<Change> {
    let removable = |arg: &&String| {
        (arg.starts_with('-') || arg.starts_with('/'))
            && !arg.contains("${")
            && !PAIRED.contains(&arg.as_str())
    };
    let defaults = if args
        .iter()
        .filter(removable)
        .any(|arg| arg.starts_with('/'))
    {
        SLASH
    } else {
        DASH
    };
    let added: Vec<String> = if candidates.is_empty() {
        defaults.iter().map(|&flag| flag.to_owned()).collect()
    } else {
        candidates.to_vec()
    };
    args.iter()
        .filter(removable)
        .map(|arg| Change::Remove(arg.clone()))
        .chain(
            added
                .into_iter()
                .filter(|flag| !args.contains(flag))
                .map(Change::Add),
        )
        .collect()
}

/// `args` with `change` made; a removal drops every copy of the flag.
fn applied(args: &[String], change: &Change) -> Vec<String> {
    match change {
        Change::Remove(flag) => args.iter().filter(|arg| *arg != flag).cloned().collect(),
        Change::Add(flag) => std::iter::once(flag.clone())
            .chain(args.iter().cloned())
            .collect(),
    }
}

/// Compiles the step as it is, then once per change, within `limits`, until the
/// function matches the reference.
pub(crate) fn sweep(loaded: &Loaded, wanted: &Sweep<'_>) -> Result<Outcome> {
    let step = loaded.step(wanted.step)?.clone();
    let reference_object = reference_of(&step, wanted.reference_object)?;
    ensure!(
        step.inputs.iter().all(|input| input.starts_with("source/")),
        "step {} reads earlier outputs; sweep a compile step",
        wanted.step
    );
    let object = step.object()?.to_owned();
    let reference = fs::read(loaded.root.join(reference_object))
        .with_context(|| format!("cannot read {}", reference_object.display()))?;
    let function =
        binary::function(&reference, wanted.symbol).context("in the reference object")?;
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    let (stage, headers) = build::stage(loaded, &compiler, &loaded.state().join("flags"))?;
    let mut outcome = Outcome {
        step: wanted.step.into(),
        symbol: wanted.symbol.into(),
        tried: 0,
        already_matches: false,
        found: None,
        trials: Vec::new(),
        accepted: false,
        regressed: Vec::new(),
        stop: Some(Stop::Exhausted),
        limits: wanted.limits,
    };
    let mut meter = Meter::new(wanted.limits);
    let queue =
        std::iter::once(None).chain(changes(&step.args, wanted.candidates).into_iter().map(Some));
    for change in queue {
        let mut trial = step.clone();
        if let Some(change) = &change {
            trial.args = applied(&step.args, change);
        }
        outcome.tried += 1;
        ui::note(&format!(
            "[{}] {}",
            outcome.tried,
            describe(change.as_ref())
        ));
        let built = build::run_step(loaded, &catalog, &compiler, &stage, &trial, &headers, true)
            .and_then(|_| Ok(fs::read(stage.build().join(&object))?));
        let (distance, error, matched) = match built {
            Ok(built) => (
                score::distance(&reference, &built, wanted.symbol, step.isa()),
                None,
                binary::function(&built, wanted.symbol).is_ok_and(|got| got == function),
            ),
            Err(error) => (None, Some(format!("{error:#}")), false),
        };
        outcome.trials.push(Trial {
            change: change.clone(),
            distance,
            error,
        });
        if matched {
            match change {
                None => outcome.already_matches = true,
                Some(change) => outcome.found = Some(change),
            }
            outcome.stop = None;
            break;
        }
        if let Some(stop) = meter.record(distance) {
            outcome.stop = Some(stop);
            break;
        }
    }
    stage.finish();
    if wanted.accept
        && let Some(change) = &outcome.found
    {
        let mut changed = step;
        changed.args = applied(&changed.args, change);
        outcome.regressed = accept::regressions(loaded, &changed, &reference)?;
        if outcome.regressed.is_empty() {
            loaded.set_args(wanted.step, &changed.args)?;
            outcome.accepted = true;
        }
    }
    Ok(outcome)
}

/// A one-line description of a change.
pub(crate) fn describe(change: Option<&Change>) -> String {
    match change {
        None => "the step as it is".to_owned(),
        Some(Change::Remove(flag)) => format!("without {flag}"),
        Some(Change::Add(flag)) => format!("with {flag}"),
    }
}
