//! `rbit grind`: a bounded search for the declaration-only prelude that makes
//! one function compile to the reference bytes. Candidates are tried from
//! the smallest rendered prelude up, so the first match is the cheapest one.
//! Each i386 candidate is also tried with every register rename, because a
//! prelude that fixes everything but register allocation is a match too.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::addon::{Addon, Judge};
use crate::catalog::Catalog;
use crate::failure;
use crate::limits::{Limits, Meter, Stop};
use crate::project::{Loaded, Prelude, Rewrite, Step};
use crate::rewrite::{self, Registers};
use crate::script::{Halt, Limits as ScriptLimits};
use crate::ui;
use crate::{accept, build};
use crate::{binary, verify};

/// What bounds a grind: its own search, and each call of an add-on's script.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Caps {
    pub(crate) search: Limits,
    pub(crate) addon: ScriptLimits,
}

/// What a grind found.
#[derive(Debug, Serialize)]
pub(crate) struct Outcome {
    pub(crate) step: String,
    pub(crate) symbol: String,
    /// Candidates compiled, the current prelude included.
    pub(crate) tried: usize,
    /// Whether the step already matches without a change.
    pub(crate) already_matches: bool,
    /// The cheapest match, if any.
    pub(crate) found: Option<Match>,
    /// Whether `found` was written to `reprobit.toml`.
    pub(crate) accepted: bool,
    /// Functions of the unit that matched before and would not with `found`, which
    /// refuse an accept.
    pub(crate) regressed: Vec<String>,
    /// Why the search ended without a match; `None` when it found one.
    pub(crate) stop: Option<Stop>,
    /// The limits it ran under.
    pub(crate) limits: Limits,
}

/// A prelude and register rename that make a function match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Match {
    /// The prelude, or `None` to compile without one.
    pub(crate) prelude: Option<Prelude>,
    /// Registers renamed after the compile; empty for none.
    pub(crate) registers: Registers,
    /// Add-on rewrites to append to the step; empty for none.
    pub(crate) rewrite: Vec<Rewrite>,
}

/// Every candidate in the given families, smallest rendering first.
pub(crate) fn candidates(families: &[String]) -> Vec<Prelude> {
    let wants = |name: &str| families.is_empty() || families.iter().any(|family| family == name);
    let mut all = Vec::new();
    if wants("shape") {
        all.extend((1..=10).flat_map(|classes| {
            (classes..=classes * 10).map(move |functions| Prelude::Shape { classes, functions })
        }));
    }
    if wants("pad") {
        all.extend((1..=10).flat_map(|classes| {
            (1..=10).map(move |functions| Prelude::Pad { classes, functions })
        }));
    }
    if wants("forward") {
        all.extend((1..=100).map(|count| Prelude::Forward { count }));
    }
    if wants("extern") {
        all.extend((1..=100).map(|count| Prelude::Extern { count }));
    }
    all.sort_by_key(|prelude| prelude.render().len());
    all
}

/// Searches candidates for `step`, within `caps`, until `symbol` matches the
/// same symbol in `reference_object`, by default the step's `reference-object`. With
/// `accept`, the match is saved.
pub(crate) fn grind(
    loaded: &Loaded,
    step_id: &str,
    symbol: &str,
    reference_object: Option<&Path>,
    families: &[String],
    caps: Caps,
    accept: bool,
) -> Result<Outcome> {
    let limits = caps.search;
    let step = loaded.step(step_id)?.clone();
    let reference_object = reference_of(&step, reference_object)?;
    ensure!(
        step.inputs.iter().all(|input| input.starts_with("source/")),
        "step {step_id} reads earlier outputs; grind a compile step"
    );
    let object = step.object()?.to_owned();
    let renames = families.is_empty() || families.iter().any(|family| family == "registers");
    let reference = fs::read(loaded.root.join(reference_object))
        .with_context(|| format!("cannot read {}", reference_object.display()))?;
    let wanted = binary::function(&reference, symbol).context("in the reference object")?;
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    let (stage, headers) = build::stage(loaded, &compiler, &loaded.state().join("grind"))?;
    let mut outcome = Outcome {
        step: step_id.into(),
        symbol: symbol.into(),
        tried: 0,
        already_matches: false,
        found: None,
        accepted: false,
        regressed: Vec::new(),
        stop: Some(Stop::Exhausted),
        limits,
    };
    let mut meter = Meter::new(limits);
    let judge = Judge::open(loaded)?;
    let current = Match {
        prelude: step.prelude.clone(),
        registers: step.registers.get(symbol).cloned().unwrap_or_default(),
        rewrite: Vec::new(),
    };
    let addons = chosen_addons(&catalog, loaded, families, caps.addon)?;
    let reference_path = loaded.root.join(reference_object);
    let current_prelude = current.prelude.clone();
    let queue = std::iter::once(current_prelude.clone()).chain(
        candidates(families)
            .into_iter()
            .filter(|candidate| Some(candidate) != current_prelude.as_ref())
            .map(Some),
    );
    for candidate in queue {
        let mut trial = step.clone();
        trial.prelude.clone_from(&candidate);
        trial.registers.remove(symbol);
        outcome.tried += 1;
        ui::note(&format!(
            "[{}] {}",
            outcome.tried,
            candidate
                .as_ref()
                .map_or_else(|| "no prelude".to_owned(), describe)
        ));
        build::run_step(loaded, &catalog, &compiler, &stage, &trial, &headers, true)?;
        let built = fs::read(stage.build().join(&object))?;
        let fix = match binary::function(&built, symbol) {
            Err(_) => None,
            Ok(function) => match matching_registers(&built, &function, &wanted, renames) {
                Some(registers) => Some((registers, Vec::new())),
                None => match propose(
                    &addons,
                    &stage.build().join(&object),
                    &reference_path,
                    symbol,
                    &wanted,
                )? {
                    Ok(rewrite) => rewrite.map(|rewrite| (Registers::new(), vec![rewrite])),
                    Err(stop) => {
                        outcome.stop = Some(stop);
                        break;
                    }
                },
            },
        };
        if let Some((registers, rewrite)) = fix {
            let found = Match {
                prelude: candidate,
                registers,
                rewrite,
            };
            if found == current {
                outcome.already_matches = true;
            } else {
                outcome.found = Some(found);
            }
            outcome.stop = None;
            break;
        }
        let distance = judge.distance(&reference, &built, symbol, step.isa())?;
        if let Some(stop) = meter.record(distance) {
            outcome.stop = Some(stop);
            break;
        }
    }
    stage.finish();
    if accept {
        settle(loaded, step, &reference, &mut outcome)?;
    }
    Ok(outcome)
}

/// Saves the outcome's match unless it would cost another function of the unit its match.
fn settle(loaded: &Loaded, step: Step, reference: &[u8], outcome: &mut Outcome) -> Result<()> {
    let Some(found) = &outcome.found else {
        return Ok(());
    };
    let id = step.id.clone();
    outcome.regressed =
        accept::regressions(loaded, &applied(step, &outcome.symbol, found), reference)?;
    if outcome.regressed.is_empty() {
        save(loaded, &id, &outcome.symbol, found)?;
        outcome.accepted = true;
    }
    Ok(())
}

/// `step` with `found` made for `symbol`, as `save` would write it.
fn applied(mut step: Step, symbol: &str, found: &Match) -> Step {
    step.prelude.clone_from(&found.prelude);
    if found.registers.is_empty() {
        step.registers.remove(symbol);
    } else {
        step.registers
            .insert(symbol.to_owned(), found.registers.clone());
    }
    step.rewrite.extend(found.rewrite.iter().cloned());
    step
}

/// Writes `found` for `symbol` into the step in `reprobit.toml`.
fn save(loaded: &Loaded, step_id: &str, symbol: &str, found: &Match) -> Result<()> {
    loaded.set_prelude(step_id, found.prelude.as_ref())?;
    loaded.set_registers(step_id, symbol, &found.registers)?;
    if !found.rewrite.is_empty() {
        loaded.add_rewrites(step_id, &found.rewrite)?;
    }
    Ok(())
}

/// The reference object to grind against: the one given, else the step's `reference-object`.
pub(crate) fn reference_of<'a>(step: &'a Step, given: Option<&'a Path>) -> Result<&'a Path> {
    match (given, step.reference_object.as_deref()) {
        (Some(path), _) => Ok(path),
        (None, Some(named)) => Ok(Path::new(named)),
        (None, None) => Err(failure::Usage(format!(
            "step {} names no reference-object; pass --reference-object",
            step.id
        ))
        .into()),
    }
}

/// The register renames, none when it already matches, that turn `function`
/// from `built` into `wanted`.
fn matching_registers(
    built: &[u8],
    function: &binary::Function,
    wanted: &binary::Function,
    renames: bool,
) -> Option<Registers> {
    if function == wanted {
        return Some(Registers::new());
    }
    if !renames || function.relocations != wanted.relocations {
        return None;
    }
    let allowed = rewrite::renamable(built).unwrap_or_default();
    rewrite::permutations(allowed)
        .into_iter()
        .find(|registers| {
            rewrite::rename(function, registers, allowed).is_ok_and(|bytes| bytes == wanted.bytes)
        })
}

/// The project's add-ons that `families` names, each bounded by `limits`.
fn chosen_addons(
    catalog: &Catalog,
    loaded: &Loaded,
    families: &[String],
    limits: ScriptLimits,
) -> Result<Vec<Addon>> {
    Ok(Addon::all(catalog, loaded)?
        .into_iter()
        .map(|addon| addon.with_limits(limits))
        .filter(|addon| families.is_empty() || families.iter().any(|family| family == addon.id()))
        .collect())
}

/// The first add-on rewrite, accepted by the checker, that makes `symbol` in
/// `built` match `wanted`, or the [`Stop`] a script ran into.
fn propose(
    addons: &[Addon],
    built: &Path,
    reference: &Path,
    symbol: &str,
    wanted: &binary::Function,
) -> Result<Result<Option<Rewrite>, Stop>> {
    for addon in addons {
        let report = match addon.propose(built, reference, symbol) {
            Ok(report) => report,
            Err(error) => {
                return match error.downcast::<Halt>() {
                    Ok(Halt::Stopped(stop)) => Ok(Err(match stop {
                        Stop::Budget => Stop::AddonBudget,
                        Stop::Timeout => Stop::AddonTimeout,
                        other => other,
                    })),
                    Ok(halt) => Err(halt.into()),
                    Err(error) => Err(error),
                };
            }
        };
        for refused in &report.refused {
            ui::note(&format!(
                "add-on {} proposed `{}`, which the checker refused: {}",
                addon.id(),
                refused.args.join(" "),
                refused.reason
            ));
        }
        for applied in report.applied {
            if binary::function(&applied.object, symbol).is_ok_and(|function| &function == wanted) {
                return Ok(Ok(Some(Rewrite {
                    addon: addon.id().to_owned(),
                    args: applied.args,
                })));
            }
        }
    }
    Ok(Ok(None))
}

/// What `rbit repair` changed.
#[derive(Debug, Serialize)]
pub(crate) struct Repair {
    /// Steps whose prelude was no longer needed and was removed.
    pub(crate) dropped: Vec<String>,
    /// Steps whose prelude is still needed.
    pub(crate) kept: Vec<String>,
    /// Whether every target matches after the repair.
    pub(crate) identical: bool,
}

/// After a source edit, drops each saved prelude the build no longer needs.
/// A prelude goes only when every target still matches without it, so a
/// repair never trades an exact build for a simpler project.
pub(crate) fn repair(loaded: &Loaded) -> Result<Repair> {
    let stage = loaded.state().join("repair");
    let matches = |project: &Loaded| -> Result<bool> {
        let built = build::run(project, &stage, true)?;
        let targets = verify::compare(project, &built.stage.build())?;
        Ok(targets.iter().all(|target| target.identical))
    };
    let mut current = loaded.clone();
    let mut dropped = Vec::new();
    let mut kept = Vec::new();
    let saved: Vec<String> = loaded
        .project
        .steps
        .iter()
        .filter(|step| step.prelude.is_some())
        .map(|step| step.id.clone())
        .collect();
    for id in saved {
        let mut trial = current.clone();
        trial
            .project
            .steps
            .iter_mut()
            .filter(|step| step.id == id)
            .for_each(|step| step.prelude = None);
        if matches(&trial)? {
            loaded.set_prelude(&id, None)?;
            dropped.push(id);
            current = trial;
        } else {
            kept.push(id);
        }
    }
    let identical = matches(&current)?;
    Ok(Repair {
        dropped,
        kept,
        identical,
    })
}

/// A one-line description of a match.
pub(crate) fn describe_match(found: &Match) -> String {
    let prelude = found
        .prelude
        .as_ref()
        .map_or_else(|| "no prelude".to_owned(), describe);
    let mut parts = vec![prelude];
    if !found.registers.is_empty() {
        let renames: Vec<String> = found
            .registers
            .iter()
            .map(|(from, to)| format!("{from}->{to}"))
            .collect();
        parts.push(format!("registers {}", renames.join(" ")));
    }
    parts.extend(
        found
            .rewrite
            .iter()
            .map(|rewrite| format!("{} {}", rewrite.addon, rewrite.args.join(" "))),
    );
    parts.join(", ")
}

/// A one-line description of a prelude.
pub(crate) fn describe(prelude: &Prelude) -> String {
    match prelude {
        Prelude::Shape { classes, functions } => {
            format!("shape classes={classes} functions={functions}")
        }
        Prelude::Pad { classes, functions } => {
            format!("pad classes={classes} functions={functions}")
        }
        Prelude::Forward { count } => format!("forward count={count}"),
        Prelude::Extern { count } => format!("extern count={count}"),
    }
}
