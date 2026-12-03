//! `rbit score`: per-function grades of a built object against its reference,
//! or of every unit in a project that names reference objects.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::Outcome;
use super::objdiff::units;
use super::progress;
use super::project::newest_build;
use crate::addon::{Judge, Reference, read_map};
use crate::project::{Loaded, MATCHED, Step};
use crate::score::{self, Grade, Summary};

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

/// What to grade: two objects, or a project's units.
pub(super) struct Request {
    pub(super) objects: Vec<PathBuf>,
    pub(super) dir: PathBuf,
    pub(super) symbols: Vec<String>,
    /// Pass unless a recorded match was lost, so unfinished functions do not fail the run.
    pub(super) regressions: bool,
    /// Drop graded functions that no longer match from the record.
    pub(super) forget: bool,
}

pub(super) fn score(request: &Request) -> Result<Outcome> {
    let summary = match request.objects.as_slice() {
        [_, ..] if request.regressions || request.forget => {
            bail!("--regressions and --forget read the project's record; give no objects")
        }
        [reference, built] => {
            score::score(&read(reference)?, &read(built)?, &request.symbols, None)?
        }
        [] => project(&Loaded::open(&request.dir)?, request)?,
        _ => bail!("give a reference object and a built object, or neither to score the project"),
    };
    let mut text = String::new();
    for item in &summary.symbols {
        let unit = item
            .unit
            .as_ref()
            .map_or_else(String::new, |unit| format!("{unit}: "));
        let lost = if item.regressed { " [regressed]" } else { "" };
        let lost = match &item.twin {
            Some(twin) => match &twin.unit {
                Some(unit) => format!("{lost} [twin of {unit}: {}]", twin.name),
                None => format!("{lost} [twin of {}]", twin.name),
            },
            None => lost.to_owned(),
        };
        match item.grade {
            Grade::Exact => {}
            Grade::Reloc => writeln!(text, "reloc      {unit}{}", item.name)?,
            Grade::Missing => writeln!(text, "missing    {unit}{}{lost}", item.name)?,
            Grade::Different => {
                let distance = match (item.distance, item.max_distance) {
                    (Some(distance), Some(max)) => format!(", distance {distance} of {max}"),
                    _ => String::new(),
                };
                writeln!(
                    text,
                    "different  {unit}{} ({:.2}% of bytes agree{distance}){lost}",
                    item.name, item.matching_percent
                )?;
            }
        }
    }
    writeln!(
        text,
        "{:.2}% matched ({}/{}): {} exact, {} reloc, {} different, {} missing, {} regressed",
        summary.matched_percent,
        summary.exact + summary.reloc,
        summary.functions,
        summary.exact,
        summary.reloc,
        summary.different,
        summary.missing,
        summary.regressed,
    )?;
    let ok = if request.regressions {
        summary.regressed == 0
    } else {
        summary.different == 0 && summary.missing == 0
    };
    Ok(Outcome {
        ok,
        json: serde_json::to_value(&summary)?,
        text,
    })
}

/// Every unit's functions, recorded in `reprobit.matched`.
fn project(loaded: &Loaded, request: &Request) -> Result<Summary> {
    let mut scored = graded(loaded, &request.symbols, None)?;
    remember(&loaded.root.join(MATCHED), &mut scored, request.forget)?;
    let summary = score::total(scored);
    // A score of chosen symbols covers part of the project, so it is no progress snapshot.
    if request.symbols.is_empty() {
        progress::record(&loaded.state(), &summary)?;
    }
    Ok(summary)
}

/// Every unit's functions, or `symbols` of them, built in `build`, else in the newer of the
/// `rbit build` and `rbit verify` builds; a unit whose object is not built yet counts as missing.
pub(super) fn graded(
    loaded: &Loaded,
    symbols: &[String],
    build: Option<&Path>,
) -> Result<Vec<score::Scored>> {
    let units = units(loaded)?;
    let linked: Vec<&Step> = loaded
        .project
        .steps
        .iter()
        .filter(|step| step.reference_binary.is_some())
        .collect();
    if units.is_empty() && linked.is_empty() {
        bail!(
            "no step names a reference-object or reference-binary; pass two objects, or add `reference-object` to each compile step"
        );
    }
    let judge = Judge::open(loaded)?;
    let mut scored = Vec::new();
    for step in linked {
        scored.extend(linked_unit(loaded, &judge, step, symbols, build)?);
    }
    for unit in units {
        let reference = read(&loaded.root.join(&unit.reference))?;
        let isa = loaded.step(&unit.step)?.isa();
        let built = build_of(loaded, build, &unit.object).map(|build| build.join(&unit.object));
        let mut graded = if let Some(built) = built {
            let names: Vec<String> = if symbols.is_empty() {
                Vec::new()
            } else {
                let defined = crate::binary::functions(&reference)?;
                symbols
                    .iter()
                    .filter(|name| defined.contains(name))
                    .cloned()
                    .collect()
            };
            if !symbols.is_empty() && names.is_empty() {
                continue;
            }
            let object = read(&built)?;
            let mut graded = score::score(&reference, &object, &names, isa)?.symbols;
            judge.apply(&mut graded, &object, &Reference::Object(&reference))?;
            graded
        } else {
            score::unbuilt(&reference, isa)?
                .into_iter()
                .filter(|item| symbols.is_empty() || symbols.contains(&item.name))
                .collect()
        };
        for item in &mut graded {
            item.unit = Some(unit.step.clone());
        }
        scored.extend(graded);
    }
    if scored.is_empty() && symbols.is_empty() {
        bail!("no function to grade; run `rbit build` so each reference-binary step has an object");
    }
    if scored.is_empty() {
        bail!("no unit defines {}", symbols.join(", "));
    }
    Ok(scored)
}

/// The functions of a step built against a linked reference binary and its symbol map. A step
/// not built yet has no functions to name, so it grades nothing.
fn linked_unit(
    loaded: &Loaded,
    judge: &Judge,
    step: &Step,
    symbols: &[String],
    build: Option<&Path>,
) -> Result<Vec<score::Scored>> {
    let (Some(binary), Some(map)) = (&step.reference_binary, &step.reference_symbols) else {
        return Ok(Vec::new());
    };
    let object = step.object()?.replace('\\', "/");
    let Some(build) = build_of(loaded, build, &object) else {
        return Ok(Vec::new());
    };
    let map = symbol_map(loaded, map)?;
    let image = read(&loaded.root.join(binary))?;
    let built = read(&build.join(&object))?;
    let mut graded = score::score_linked(&image, &map, &built, symbols, step.isa())
        .with_context(|| format!("step {}", step.id))?
        .symbols;
    judge
        .apply(
            &mut graded,
            &built,
            &Reference::Linked {
                image: &image,
                map: &map,
            },
        )
        .with_context(|| format!("step {}", step.id))?;
    for item in &mut graded {
        item.unit = Some(step.id.clone());
    }
    Ok(graded)
}

/// The build directory holding `file`: `build` when given, else the newer of the `rbit build`
/// and `rbit verify` builds, as `rbit diff` compares.
pub(super) fn build_of(loaded: &Loaded, build: Option<&Path>, file: &str) -> Option<PathBuf> {
    match build {
        Some(build) => build.join(file).is_file().then(|| build.to_path_buf()),
        None => newest_build(loaded, file),
    }
}

/// `symbols`, or every function the step's reference defines when empty, of `step` graded
/// from the object at `built`, against its reference object or its linked reference binary.
pub(super) fn unit_graded(
    loaded: &Loaded,
    step: &Step,
    built: &Path,
    symbols: &[String],
) -> Result<Vec<score::Scored>> {
    let built = read(built)?;
    let judge = Judge::open(loaded)?;
    let graded = if let Some(reference) = &step.reference_object {
        let reference = read(&loaded.root.join(reference))?;
        let mut graded = score::score(&reference, &built, symbols, step.isa())?.symbols;
        judge.apply(&mut graded, &built, &Reference::Object(&reference))?;
        graded
    } else if let (Some(binary), Some(map)) = (&step.reference_binary, &step.reference_symbols) {
        let image = read(&loaded.root.join(binary))?;
        let map = symbol_map(loaded, map)?;
        let mut graded = score::score_linked(&image, &map, &built, symbols, step.isa())?.symbols;
        judge.apply(
            &mut graded,
            &built,
            &Reference::Linked {
                image: &image,
                map: &map,
            },
        )?;
        graded
    } else {
        bail!("step {} names no reference to grade against", step.id);
    };
    Ok(graded)
}

/// The symbol map at `map`, relative to the project, read by the add-on of `hooks.symbols`
/// when the project names one and by the built-in reader otherwise.
pub(super) fn symbol_map(loaded: &Loaded, map: &str) -> Result<score::carve::SymbolMap> {
    let path = loaded.root.join(map);
    if let Some(id) = &loaded.project.hooks.symbols {
        return read_map(loaded, id, map, read(&path)?)
            .with_context(|| format!("in {}", path.display()));
    }
    score::carve::parse(
        &fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?,
    )
    .with_context(|| format!("in {}", path.display()))
}

/// Marks each recorded function that no longer matches as regressed, then adds this run's
/// matches to the record. Functions this run did not grade keep their entries.
fn remember(path: &Path, scored: &mut [score::Scored], forget: bool) -> Result<()> {
    let before: BTreeSet<String> = match fs::read_to_string(path) {
        Ok(text) => text.lines().map(str::to_owned).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
        Err(error) => return Err(error).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut after = before.clone();
    for item in scored.iter_mut() {
        let key = format!(
            "{}\t{}",
            item.unit.as_deref().unwrap_or_default(),
            item.name
        );
        if matches!(item.grade, Grade::Exact | Grade::Reloc) {
            after.insert(key);
        } else if forget {
            after.remove(&key);
        } else {
            item.regressed = before.contains(&key);
        }
    }
    if after != before {
        let mut text = String::new();
        for key in &after {
            text.push_str(key);
            text.push('\n');
        }
        fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(())
}
