//! The worker loop. `rbit triage` lists the functions worth a worker's time next, cheapest
//! first; `rbit claim` hands one to a worker with its context; `rbit submit` compiles the
//! worker's source and returns a typed verdict.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};

use super::score::{build_of, graded, symbol_map, unit_graded};
use super::{Outcome, shown};
use crate::binary::{self, Function};
use crate::catalog::Catalog;
use crate::decode::{self, Isa};
use crate::limits::Limits;
use crate::project::{Loaded, Step};
use crate::score::{self, Grade, Scored, Twin};
use crate::work::{self, Key};
use crate::{build, digest};

/// Why a function is worth an attempt, cheapest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum Reason {
    /// A matched function shares its reference shape, so its source can be copied.
    Twin,
    /// Within a tenth of its reference.
    Near,
    Different,
    Missing,
}

/// The attempts a function has used and has left.
#[derive(Debug, Clone, Serialize)]
struct Budget {
    attempts: usize,
    limit: usize,
    left: usize,
}

/// One function to hand to a worker.
#[derive(Debug, Clone, Serialize)]
struct Entry {
    unit: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    demangled: Option<String>,
    reason: Reason,
    grade: Grade,
    #[serde(skip_serializing_if = "Option::is_none")]
    distance: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_distance: Option<u64>,
    /// The score hook's distance, which ranks the entry where there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<u64>,
    matching_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    twin: Option<Twin>,
    budget: Budget,
}

impl Entry {
    fn key(&self) -> Key {
        Key {
            unit: self.unit.clone().unwrap_or_default(),
            name: self.name.clone(),
        }
    }
}

fn reason(item: &Scored) -> Reason {
    if item.twin.is_some() {
        Reason::Twin
    } else if item.near() {
        Reason::Near
    } else if item.grade == Grade::Missing {
        Reason::Missing
    } else {
        Reason::Different
    }
}

fn budget(attempts: usize, limit: usize) -> Budget {
    Budget {
        attempts,
        limit,
        left: limit.saturating_sub(attempts),
    }
}

/// Every function that does not match and has attempts left, cheapest first, and how many
/// ran out of attempts.
fn entries(loaded: &Loaded) -> Result<(Vec<Entry>, usize)> {
    let summary = score::total(graded(loaded, &[], None)?);
    let spent = work::attempts(&loaded.state())?;
    let mut stopped = 0;
    let mut entries = Vec::new();
    for item in summary.symbols {
        if matches!(item.grade, Grade::Exact | Grade::Reloc) {
            continue;
        }
        let key = Key {
            unit: item.unit.clone().unwrap_or_default(),
            name: item.name.clone(),
        };
        let budget = budget(spent.get(&key).map_or(0, Vec::len), work::ATTEMPTS);
        if budget.left == 0 {
            stopped += 1;
            continue;
        }
        entries.push(Entry {
            demangled: crate::demangle::readable(&item.name),
            reason: reason(&item),
            unit: item.unit,
            name: item.name,
            grade: item.grade,
            distance: item.distance,
            max_distance: item.max_distance,
            score: item.score,
            matching_percent: item.matching_percent,
            twin: item.twin,
            budget,
        });
    }
    // Stable, so equal keys keep the project's unit and symbol order.
    entries.sort_by_key(|entry| {
        (
            entry.reason,
            entry.score.or(entry.distance).unwrap_or(u64::MAX),
        )
    });
    Ok((entries, stopped))
}

pub(super) fn triage(loaded: &Loaded, limit: usize) -> Result<Outcome> {
    let (mut entries, stopped) = entries(loaded)?;
    let total = entries.len();
    entries.truncate(limit);
    let mut text = String::new();
    for entry in &entries {
        let unit = entry.unit.as_deref().unwrap_or_default();
        let twin = entry
            .twin
            .as_ref()
            .map_or_else(String::new, |twin| format!(", copy {}", twin.name));
        writeln!(
            text,
            "{:<9}  {unit}: {}{} ({} attempts left{twin})",
            format!("{:?}", entry.reason).to_lowercase(),
            entry.name,
            shown(entry.demangled.as_deref()),
            entry.budget.left
        )?;
    }
    writeln!(
        text,
        "{} of {total} listed; {stopped} stopped at their budget",
        entries.len()
    )?;
    Ok(Outcome {
        ok: true,
        json: json!({ "functions": entries, "total": total, "stopped": stopped }),
        text,
    })
}

/// What `rbit claim` asks for.
#[derive(Debug, clap::Args)]
pub(crate) struct ClaimArgs {
    /// Project directory.
    #[arg(default_value = ".")]
    dir: PathBuf,
    /// The function's unit (compile step id); default any unit.
    #[arg(long)]
    unit: Option<String>,
    /// The function to claim; default the first one triage lists that no claim holds.
    #[arg(long)]
    name: Option<String>,
    /// Seconds the claim holds before another worker may take the function.
    #[arg(long, default_value_t = work::TIMEOUT)]
    timeout: u64,
    /// Attempts the function may have logged in all before a submission stops; a lead
    /// raises it to hand a stopped function on.
    #[arg(long, default_value_t = work::ATTEMPTS)]
    attempts: usize,
    /// Attempts in a row without a lower distance before a submission stops.
    #[arg(long, default_value_t = work::STALL)]
    stall: usize,
}

impl ClaimArgs {
    fn limits(&self) -> Limits {
        Limits {
            attempts: self.attempts,
            stall: self.stall,
            timeout: self.timeout,
        }
    }
}

pub(super) fn claim(wanted: &ClaimArgs) -> Result<Outcome> {
    let loaded = &Loaded::open(&wanted.dir)?;
    let state = loaded.state();
    let (entries, _) = entries(loaded)?;
    let picked = match &wanted.name {
        Some(name) => named(loaded, wanted, name, &entries)?,
        None => next(&state, wanted, &entries)?,
    };
    let Some((id, key, entry)) = picked else {
        return Ok(Outcome {
            ok: true,
            json: json!({ "claim": null }),
            text: "Nothing to claim: every function is matched, claimed, or out of attempts\n"
                .into(),
        });
    };
    let context = context(loaded, &key, entry.as_ref(), wanted.attempts)?;
    let text = format!(
        "Claimed {}: {}{} as {id}; submit with `rbit submit --claim {id} --source FILE`\n",
        key.unit,
        key.name,
        shown(crate::demangle::readable(&key.name).as_deref())
    );
    let mut json = json!({ "claim": id });
    if let (Value::Object(json), Value::Object(context)) = (&mut json, context) {
        json.extend(context);
    }
    Ok(Outcome {
        ok: true,
        json,
        text,
    })
}

/// A claim on `name`, with its triage entry when it has one.
fn named(
    loaded: &Loaded,
    wanted: &ClaimArgs,
    name: &str,
    entries: &[Entry],
) -> Result<Option<(String, Key, Option<Entry>)>> {
    let step = match &wanted.unit {
        Some(unit) => loaded.step(unit)?,
        None => unit_of(loaded, name)?,
    };
    let key = Key {
        unit: step.id.clone(),
        name: name.to_owned(),
    };
    Ok(
        work::take(&loaded.state(), &key, wanted.limits())?.map(|id| {
            let entry = entries.iter().find(|entry| entry.key() == key).cloned();
            (id, key, entry)
        }),
    )
}

/// A claim on the first of `entries`, in `wanted.unit` if given, that no claim holds.
fn next(
    state: &Path,
    wanted: &ClaimArgs,
    entries: &[Entry],
) -> Result<Option<(String, Key, Option<Entry>)>> {
    let open = entries.iter().filter(|entry| {
        wanted
            .unit
            .as_ref()
            .is_none_or(|unit| entry.unit.as_ref() == Some(unit))
    });
    for entry in open {
        let key = entry.key();
        if work::held(state, &key)? {
            continue;
        }
        // Another worker may take it between the check and the claim; then try the next.
        if let Some(id) = work::take(state, &key, wanted.limits())? {
            return Ok(Some((id, key, Some(entry.clone()))));
        }
    }
    Ok(None)
}

/// The step whose reference defines `name`.
fn unit_of<'a>(loaded: &'a Loaded, name: &str) -> Result<&'a Step> {
    for step in &loaded.project.steps {
        if let Some(reference) = &step.reference_object {
            let bytes = read(&loaded.root.join(reference))?;
            if binary::functions(&bytes)?
                .iter()
                .any(|defined| defined == name)
            {
                return Ok(step);
            }
        } else if let Some(map) = &step.reference_symbols
            && symbol_map(loaded, map)?.contains_key(name)
        {
            return Ok(step);
        }
    }
    Err(anyhow::Error::new(crate::failure::Usage(format!(
        "no unit's reference defines {name}"
    ))))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

/// The source file a step compiles, relative to the project.
fn source_of(step: &Step) -> Option<&str> {
    step.inputs
        .iter()
        .find_map(|input| input.strip_prefix("source/"))
}

/// What a worker needs to start on `key`.
fn context(loaded: &Loaded, key: &Key, entry: Option<&Entry>, limit: usize) -> Result<Value> {
    let step = loaded.step(&key.unit)?;
    let (reference, callers, isa) = reference(loaded, step, &key.name)?;
    let assembly = reference
        .as_ref()
        .map_or_else(Vec::new, |function| assembly(function, isa));
    let data: Vec<&str> = reference.as_ref().map_or_else(Vec::new, |function| {
        let mut names: Vec<&str> = function
            .relocations
            .iter()
            .map(|(_, name)| name.as_str())
            .collect();
        names.dedup();
        names
    });
    let twin = entry.and_then(|entry| entry.twin.as_ref()).map(|twin| {
        let source = twin
            .unit
            .as_deref()
            .and_then(|unit| loaded.step(unit).ok())
            .and_then(source_of);
        json!({ "unit": twin.unit, "name": twin.name, "source": source })
    });
    let attempts = work::attempts(&loaded.state())?
        .remove(key)
        .unwrap_or_default();
    Ok(json!({
        "unit": key.unit,
        "name": key.name,
        "demangled": crate::demangle::readable(&key.name),
        "source": source_of(step),
        "assembly": assembly,
        "data": data,
        "callers": callers,
        "twin": twin,
        "budget": budget(attempts.len(), limit),
        "attempts": attempts,
        "grade": entry.map(|entry| entry.grade),
        "distance": entry.and_then(|entry| entry.distance),
        "max_distance": entry.and_then(|entry| entry.max_distance),
    }))
}

/// The reference function, the reference functions that relocate it, and the instruction
/// set of its code where `decode` reads it. A linked reference whose map gives no size yields no function.
fn reference(
    loaded: &Loaded,
    step: &Step,
    name: &str,
) -> Result<(Option<Function>, Vec<String>, Option<Isa>)> {
    if let Some(path) = &step.reference_object {
        let bytes = read(&loaded.root.join(path))?;
        let mut callers = Vec::new();
        for other in binary::functions(&bytes)? {
            if other != name
                && binary::function(&bytes, &other)?
                    .relocations
                    .iter()
                    .any(|(_, target)| target == name)
            {
                callers.push(other);
            }
        }
        let function = binary::function(&bytes, name).ok();
        return Ok((function, callers, Isa::of_unit(step.isa(), &bytes)?));
    }
    let (Some(binary), Some(map)) = (&step.reference_binary, &step.reference_symbols) else {
        return Ok((None, Vec::new(), None));
    };
    let map = symbol_map(loaded, map)?;
    let image = read(&loaded.root.join(binary))?;
    let isa = Isa::of_unit(step.isa(), &image)?;
    let function = match map.get(name) {
        Some(place) => match place.size {
            Some(size) => Some(score::carve::carve(
                &object::File::parse(image.as_slice()).context("in the reference binary")?,
                place.address,
                size,
            )?),
            None => None,
        },
        None => None,
    };
    Ok((function, Vec::new(), isa))
}

/// The function's instructions, one per line with its offset, as text from its
/// architecture's decoder; 4-byte hex words where none reads it, the width every other
/// RISC target of the catalog uses.
fn assembly(function: &Function, isa: Option<Isa>) -> Vec<String> {
    let Some(isa) = isa else {
        return function
            .bytes
            .chunks(4)
            .enumerate()
            .map(|(index, word)| format!("{:04x}: {}", index * 4, hex::encode(word)))
            .collect();
    };
    decode::listing(isa.thumb(function.thumb), &function.bytes)
}

/// Why a claim takes no more submissions, if it does not.
fn stop_reason(claim: &work::Claim, lines: &[Value]) -> Option<&'static str> {
    if work::now() >= claim.expires {
        Some("timeout")
    } else if lines.len() >= claim.attempts {
        Some("budget")
    } else if work::stalled(lines) >= claim.stall {
        Some("stall")
    } else {
        None
    }
}

/// The tree path `--as` names, normalized to `/` separators.
///
/// # Errors
///
/// A usage error for an absolute path, one that climbs out of the project, an empty one, or
/// one naming a reference file, which no stage may hold.
fn tree_path(loaded: &Loaded, given: &str) -> Result<String> {
    let usage = |message: String| anyhow::Error::new(crate::failure::Usage(message));
    let path = Path::new(given);
    if given.is_empty()
        || path.is_absolute()
        || given.starts_with(['/', '\\'])
        || path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(usage(format!(
            "--as {given} must be a path below the project, without `..` or a leading `/`"
        )));
    }
    let tree = given.replace('\\', "/");
    let references = loaded
        .project
        .targets
        .iter()
        .map(|target| &target.reference)
        .chain(loaded.project.steps.iter().flat_map(|step| {
            [&step.reference_object, &step.reference_binary]
                .into_iter()
                .flatten()
        }));
    for reference in references {
        if reference.trim_start_matches("./") == tree {
            return Err(usage(format!(
                "--as {given} names a reference; a stage may never hold one"
            )));
        }
    }
    Ok(tree)
}

/// What `rbit submit` asks for.
#[derive(Debug, clap::Args)]
pub(crate) struct SubmitArgs {
    /// Project directory.
    #[arg(default_value = ".")]
    dir: PathBuf,
    /// The id `rbit claim` returned.
    #[arg(long)]
    claim: String,
    /// The unit's whole source file, as the worker rewrote it.
    #[arg(long)]
    source: PathBuf,
    /// Stage the source at this project-relative path, in place of the file there, so the
    /// compiler sees it at that path; default the step's own source. The tree is never written.
    #[arg(long = "as")]
    at: Option<String>,
}

/// Write `text` at `staged` in the stage, replacing what is there.
fn place(staged: &Path, text: &[u8]) -> Result<()> {
    if let Some(parent) = staged.parent() {
        fs::create_dir_all(parent)?;
    }
    // A stage copy, never the tree: a link from an earlier stage must not carry the write out.
    if staged.symlink_metadata().is_ok() {
        fs::remove_file(staged)?;
    }
    fs::write(staged, text)?;
    Ok(())
}

pub(super) fn submit(args: &SubmitArgs) -> Result<Outcome> {
    let loaded = &Loaded::open(&args.dir)?;
    let (id, source) = (args.claim.as_str(), args.source.as_path());
    let at = args
        .at
        .as_deref()
        .map(|given| tree_path(loaded, given))
        .transpose()?;
    let state = loaded.state();
    let (claim, open) = work::find(&state, id)?;
    if !open {
        return Err(anyhow::Error::new(crate::failure::Usage(format!(
            "claim {id} is closed; `rbit claim` takes a new one"
        ))));
    }
    let key = claim.key.clone();
    let step = loaded.step(&key.unit)?.clone();
    let lines = work::attempts(&state)?.remove(&key).unwrap_or_default();
    if let Some(reason) = stop_reason(&claim, &lines) {
        work::close(&state, id)?;
        let (next, best) = route(&state, &lines);
        return Ok(verdict(
            json!({ "verdict": "stop", "reason": reason, "attempts": lines.len(), "next": next, "best": best }),
            format!(
                "STOP {}: {reason}; finish it as a draft, then {}\n",
                key.name,
                if next == "permute" {
                    "run `rbit permute` on the best source"
                } else {
                    "hand it to a stronger model with `rbit claim --attempts`"
                }
            ),
        ));
    }
    let text = read(source)?;
    let hash = digest::bytes(&text);
    let placed = at.as_deref().map(Value::from);
    if lines.iter().any(|line| {
        line["source"] == hash.as_str()
            && line.get("as").cloned().unwrap_or(Value::Null)
                == placed.clone().unwrap_or(Value::Null)
    }) {
        return Ok(verdict(
            json!({ "verdict": "repeat", "attempts": lines.len() }),
            format!("REPEAT {}: this source was already scored\n", key.name),
        ));
    }
    let file = source_of(&step).with_context(|| format!("step {} reads no source", step.id))?;
    work::keep(&state, &hash, &text)?;
    let object = step.object()?.to_owned();
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    // A stage of the claim's own, so parallel workers never share an object.
    let (stage, headers) = build::stage(
        loaded,
        &compiler,
        &state.join("work").join("stage").join(id),
    )?;
    let staged = stage.source().join(at.as_deref().unwrap_or(file));
    place(&staged, &text)?;
    let compiled = build::run_step(loaded, &catalog, &compiler, &stage, &step, &headers, false);
    stage.finish();
    let mut line = json!({ "unit": key.unit, "name": key.name, "claim": id, "source": hash, "at": work::now() });
    if let Some(tree) = &at {
        line["as"] = json!(tree);
    }
    let result = if let Err(error) = compiled {
        json!({ "verdict": "error", "message": format!("{error:#}") })
    } else {
        grade_unit(
            loaded,
            &step,
            &object,
            &stage.build().join(&object),
            &key.name,
        )?
    };
    if let (Value::Object(line), Value::Object(result)) = (&mut line, &result) {
        line.extend(result.clone());
    }
    work::append(&state, &line)?;
    let matched = matches!(result["verdict"].as_str(), Some("exact" | "reloc"));
    if matched {
        work::close(&state, id)?;
    }
    let mut json = result;
    json["attempts"] = json!(lines.len() + 1);
    report(json, &key.name)
}

/// The verdict `json` as the outcome of a submit for `name`, with a text summary.
fn report(json: Value, name: &str) -> Result<Outcome> {
    let mut text = format!(
        "{} {}{}\n",
        json["verdict"].as_str().unwrap_or_default().to_uppercase(),
        name,
        json["distance"]
            .as_u64()
            .map_or_else(String::new, |distance| format!(", distance {distance}"))
    );
    for (label, names) in [
        ("broke", &json["others"]["broken"]),
        ("fixed", &json["others"]["fixed"]),
    ] {
        let names: Vec<&str> = names
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if !names.is_empty() {
            writeln!(text, "  {label} {}: {}", names.len(), names.join(", "))?;
        }
    }
    if json["verdict"] == "broke" {
        text.push_str("  the claim stays open; fix the functions that broke, then submit again\n");
    }
    Ok(verdict(json, text))
}

/// The verdict and numbers for `name` from one compile of `step`'s unit at `built`. Every
/// function of the unit is graded, and `others` lists those whose grade changed versus the
/// unit's current build, since a unit's functions are graded together. A matching `name`
/// beside a broken function is `broke`.
fn grade_unit(
    loaded: &Loaded,
    step: &Step,
    object: &str,
    built: &Path,
    name: &str,
) -> Result<Value> {
    // A unit's functions are graded together: one compile can change any of them.
    let now = unit_graded(loaded, step, built, &[])?;
    let before = match build_of(loaded, None, object) {
        Some(dir) => Some(unit_graded(loaded, step, &dir.join(object), &[])?),
        None => None,
    };
    let others = before.map(|before| others(name, &before, &now));
    let graded = now
        .into_iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| Scored::absent(name));
    let broke = others
        .as_ref()
        .is_some_and(|others| !others.broken.is_empty());
    let verdict = match graded.grade {
        Grade::Exact | Grade::Reloc if broke => "broke",
        Grade::Exact => "exact",
        Grade::Reloc => "reloc",
        Grade::Missing => "missing",
        Grade::Different if graded.near() => "near",
        Grade::Different => "different",
    };
    let mut result = json!({
        "verdict": verdict,
        "distance": graded.distance,
        "max_distance": graded.max_distance,
        "matching_percent": graded.matching_percent,
    });
    if verdict == "broke" {
        result["claimed"] = json!(graded.grade);
    }
    if let Some(others) = others {
        result["others"] = json!({
            "broken": others.broken,
            "fixed": others.fixed,
            "broken_count": others.broken.len(),
            "fixed_count": others.fixed.len(),
        });
    }
    Ok(result)
}

/// What a submission changed in the unit's other functions.
struct Others {
    broken: Vec<String>,
    fixed: Vec<String>,
}

/// The functions other than `claimed` that matched in `before` and do not in `now`, and the
/// ones that did not match and do. A function `now` lacks does not match.
fn others(claimed: &str, before: &[Scored], now: &[Scored]) -> Others {
    let matched = |items: &[Scored]| -> HashSet<String> {
        items
            .iter()
            .filter(|item| matches!(item.grade, Grade::Exact | Grade::Reloc))
            .map(|item| item.name.clone())
            .collect()
    };
    let (was, is) = (matched(before), matched(now));
    let names = |items: &[Scored], keep: &dyn Fn(&str) -> bool| -> Vec<String> {
        items
            .iter()
            .map(|item| item.name.as_str())
            .filter(|name| *name != claimed && keep(name))
            .map(str::to_owned)
            .collect()
    };
    Others {
        broken: names(before, &|name| was.contains(name) && !is.contains(name)),
        fixed: names(now, &|name| is.contains(name) && !was.contains(name)),
    }
}

/// Where a stopped function goes next, `permute` after a near miss and `escalate`
/// otherwise, and its best attempt: the lowest distance logged, with its kept source.
fn route(state: &Path, lines: &[Value]) -> (&'static str, Value) {
    let Some(best) = lines
        .iter()
        .filter(|line| line["distance"].is_u64())
        .min_by_key(|line| line["distance"].as_u64())
    else {
        return ("escalate", Value::Null);
    };
    let next = if best["verdict"] == "near" {
        "permute"
    } else {
        "escalate"
    };
    let source = best["source"]
        .as_str()
        .map(|hash| work::kept(state, hash))
        .filter(|path| path.is_file());
    (
        next,
        json!({ "distance": best["distance"], "source": source }),
    )
}

fn verdict(json: Value, text: String) -> Outcome {
    Outcome {
        ok: true,
        json,
        text,
    }
}
