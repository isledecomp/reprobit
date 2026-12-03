//! `rbit tidy`: the mangled `extern "C"` declarations of a project and, with `--accept`, the
//! rewrite of their calls into C++ that leaves every function's verdict as it was.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};

use super::score::{graded, symbol_map};
use super::{Outcome, done, shown};
use crate::catalog::Catalog;
use crate::project::Loaded;
use crate::tidy::{self, Declared, Edit, Info, Kind, Texts};
use crate::tools::Installed;
use crate::{binary, build, ui};

/// The extensions of the files tidy reads; a step input such as a reference object is not text.
const FAMILY: [&str; 11] = [
    "c", "cc", "cpp", "cxx", "c++", "h", "hh", "hpp", "hxx", "inc", "inl",
];

pub(super) fn tidy(dir: &Path, accept: bool) -> Result<Outcome> {
    let loaded = Loaded::open(dir)?;
    let mut texts = read_sources(&loaded)?;
    let infos = tidy::survey(&texts);
    let owners = owners(&loaded);
    let mut externs = Vec::new();
    let mut text = String::new();
    let mut classes: BTreeMap<String, Declared> = BTreeMap::new();
    for info in infos.values() {
        let (value, line) = describe(&texts, info, &owners, &mut classes)?;
        externs.push(value);
        text.push_str(&line);
    }
    if !accept {
        return Ok(done(json!({ "externs": externs }), text));
    }
    let report = rewrite(&loaded, &mut texts, &infos)?;
    for edit in &report {
        writeln!(text, "{}", edit.line_of_text())?;
    }
    let count = |status: Status| report.iter().filter(|edit| edit.status == status).count();
    let (kept, reverted, skipped) = (
        count(Status::Kept),
        count(Status::Reverted),
        count(Status::Skipped),
    );
    writeln!(text, "{kept} kept, {reverted} reverted, {skipped} skipped")?;
    Ok(done(
        json!({
            "externs": externs, "edits": report, "kept": kept,
            "reverted": reverted, "skipped": skipped,
        }),
        text,
    ))
}

/// The project's C-family source and header texts by relative path; a file that is not UTF-8 is
/// not read.
fn read_sources(loaded: &Loaded) -> Result<Texts> {
    let mut texts = Texts::new();
    for file in build::sources(loaded)?.1 {
        let extension = file.rsplit('.').next().unwrap_or_default().to_lowercase();
        if !FAMILY.contains(&extension.as_str()) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(loaded.root.join(&file)) {
            texts.insert(file, text);
        }
    }
    Ok(texts)
}

/// A unit whose reference defines a symbol.
#[derive(Debug, Serialize)]
struct Owner {
    unit: String,
    via: &'static str,
}

/// For each function name, the steps whose reference object or symbol map holds it. A reference
/// that cannot be read is reported and leaves its step out.
fn owners(loaded: &Loaded) -> BTreeMap<String, Vec<Owner>> {
    let mut found: BTreeMap<String, Vec<Owner>> = BTreeMap::new();
    for step in &loaded.project.steps {
        let mut add = |names: Vec<String>, via: &'static str| {
            for name in names {
                found.entry(name).or_default().push(Owner {
                    unit: step.id.clone(),
                    via,
                });
            }
        };
        if let Some(reference) = &step.reference_object {
            let read = fs::read(loaded.root.join(reference))
                .map_err(anyhow::Error::from)
                .and_then(|bytes| binary::functions(&bytes));
            match read {
                Ok(names) => add(names, "reference-object"),
                Err(error) => ui::note(&format!(
                    "tidy: cannot read {reference} of step {}: {error:#}",
                    step.id
                )),
            }
        }
        if let (Some(_), Some(map)) = (&step.reference_binary, &step.reference_symbols) {
            match symbol_map(loaded, map) {
                Ok(places) => add(places.into_keys().collect(), "reference-symbols"),
                Err(error) => ui::note(&format!(
                    "tidy: cannot read {map} of step {}: {error:#}",
                    step.id
                )),
            }
        }
    }
    found
}

fn kind_name(kind: Kind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// One extern as JSON and as a line of text.
fn describe(
    texts: &Texts,
    info: &Info,
    owners: &BTreeMap<String, Vec<Owner>>,
    classes: &mut BTreeMap<String, Declared>,
) -> Result<(Value, String)> {
    let reading = info.reading();
    let class = info.class().map(str::to_owned);
    let declared = class.as_ref().map_or_default(|name| {
        classes
            .entry(name.clone())
            .or_insert_with(|| tidy::declared(texts, name))
            .clone()
    });
    let (calls, others) = tidy::calls(texts, info.symbol());
    let held = owners.get(info.symbol()).map_or(&[][..], Vec::as_slice);
    let value = json!({
        "symbol": info.symbol(),
        "file": info.file(),
        "line": info.line(),
        "demangled": reading.demangled,
        "class": class,
        "method": reading.method,
        "params": reading.params,
        "const": reading.is_const,
        "static": reading.is_static,
        "kind": kind_name(info.kind),
        "skip": info.skip,
        "class_declared": declared.found,
        "class_defined": declared.defined,
        "class_file": declared.file,
        "owners": held,
        "calls": calls,
        "other_uses": others,
    });
    let mut line = format!(
        "{}:{} {}{} [{}]",
        info.file(),
        info.line(),
        info.symbol(),
        shown(reading.demangled.as_deref()),
        kind_name(info.kind)
    );
    match (&class, declared.defined, declared.found) {
        (None, ..) => {}
        (Some(name), true, _) => write!(line, " class {name} defined")?,
        (Some(name), false, true) => write!(line, " class {name} forward-declared only")?,
        (Some(name), false, false) => write!(line, " class {name} not declared")?,
    }
    if let Some(why) = &info.skip {
        write!(line, "; left: {why}")?;
    }
    if !held.is_empty() {
        let units: Vec<String> = held
            .iter()
            .map(|owner| format!("{} ({})", owner.unit, owner.via))
            .collect();
        write!(line, "; owners {}", units.join(", "))?;
    }
    writeln!(line, "; {} calls, {others} other uses", calls.len())?;
    for call in &calls {
        writeln!(line, "    {}:{} {}", call.file, call.line, call.text)?;
    }
    Ok((value, line))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Kept,
    Reverted,
    Skipped,
}

/// What became of one rewrite or removal.
#[derive(Debug, Serialize)]
struct Change {
    file: String,
    line: usize,
    symbol: String,
    before: String,
    after: String,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// The `unit: function` pairs whose verdict the edit changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changed: Vec<String>,
}

impl Change {
    fn line_of_text(&self) -> String {
        let status = format!("{:?}", self.status).to_lowercase();
        let detail = match (&self.reason, self.changed.is_empty()) {
            (Some(reason), true) => format!(": {reason}"),
            (Some(reason), false) => format!(": {reason} ({})", self.changed.join(", ")),
            (None, _) => String::new(),
        };
        format!(
            "{status:<8} {}:{} {} -> {}{detail}",
            self.file,
            self.line,
            self.before,
            if self.after.is_empty() {
                "(removed)"
            } else {
                &self.after
            }
        )
    }
}

/// Each function's grade and match share, by unit and name.
type Verdicts = BTreeMap<(String, String), (String, u64)>;

/// Builds the project and grades it, to compare an edit's verdicts with the original's.
struct Gate<'a> {
    loaded: &'a Loaded,
    catalog: Catalog,
    compiler: Installed,
}

impl Gate<'_> {
    fn measure(&self) -> Result<Verdicts> {
        let root = self.loaded.state().join("tidy");
        match fs::remove_dir_all(&root) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot clear {}", root.display()));
            }
        }
        let (stage, headers) = build::stage(self.loaded, &self.compiler, &root)?;
        let graded = (|| {
            for step in &self.loaded.project.steps {
                build::run_step(
                    self.loaded,
                    &self.catalog,
                    &self.compiler,
                    &stage,
                    step,
                    &headers,
                    true,
                )?;
            }
            graded(self.loaded, &[], Some(&stage.build()))
        })();
        stage.finish();
        Ok(graded?
            .into_iter()
            .map(|item| {
                (
                    (item.unit.unwrap_or_default(), item.name),
                    (format!("{:?}", item.grade), item.matching_percent.to_bits()),
                )
            })
            .collect())
    }

    /// Writes `edit`'s files, measures, and keeps them only when every verdict equals
    /// `baseline`; otherwise puts `texts`' versions back.
    fn try_edit(&self, edit: &Edit, texts: &Texts, baseline: &Verdicts) -> Result<Verdict> {
        for (file, text) in &edit.texts {
            fs::write(self.loaded.root.join(file), text)
                .with_context(|| format!("cannot write {file}"))?;
        }
        let measured = self.measure();
        let verdict = match measured {
            Ok(after) => {
                let changed = differences(baseline, &after);
                if changed.is_empty() {
                    Verdict::Kept
                } else {
                    Verdict::Changed(changed)
                }
            }
            Err(error) => Verdict::Failed(format!("{error:#}")),
        };
        if !matches!(verdict, Verdict::Kept) {
            for file in edit.texts.keys() {
                fs::write(self.loaded.root.join(file), &texts[file])
                    .with_context(|| format!("cannot restore {file}"))?;
            }
        }
        Ok(verdict)
    }
}

/// What the gate decided about one edit.
enum Verdict {
    Kept,
    Changed(Vec<String>),
    Failed(String),
}

/// The `unit: function` pairs whose verdict is not the same in `before` and `after`.
fn differences(before: &Verdicts, after: &Verdicts) -> Vec<String> {
    before
        .keys()
        .chain(after.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|(unit, name)| format!("{unit}: {name}"))
        .collect()
}

/// Rewrites the calls of each declared symbol, then removes the declarations nothing uses,
/// keeping each edit the gate lets through. `texts` follows the files on disk.
fn rewrite(
    loaded: &Loaded,
    texts: &mut Texts,
    infos: &BTreeMap<String, Info>,
) -> Result<Vec<Change>> {
    let _lock = build::lock_state(&loaded.state())?;
    let sizes = loaded
        .project
        .tidy
        .as_ref()
        .map_or_else(Default::default, |tidy| tidy.sizes.clone());
    let sizes = &sizes;
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    let gate = Gate {
        loaded,
        catalog,
        compiler,
    };
    let baseline = gate
        .measure()
        .context("the project does not build and grade as it is, so no edit can be checked")?;
    let mut report = Vec::new();
    let mut touched: BTreeSet<String> = BTreeSet::new();
    let mut order: Vec<&Info> = infos.values().collect();
    order.sort_by_key(|info| (tidy::rank(info.kind), info.symbol().to_owned()));
    for info in order {
        let symbol = info.symbol();
        let files: Vec<String> = texts.keys().cloned().collect();
        for file in files {
            for k in (0..tidy::use_count(texts, &file, symbol)).rev() {
                let planned = tidy::plan(texts, infos, sizes, symbol, &file, k);
                let change = match planned {
                    Ok(edit) => settle(&gate, texts, &baseline, symbol, edit, &mut touched)?,
                    Err(reason) => skipped(symbol, &file, reason),
                };
                if change.status == Status::Kept {
                    touched.insert(symbol.to_owned());
                }
                report.push(change);
            }
        }
    }
    let headers = &loaded.project.headers;
    for symbol in touched.clone() {
        let files: Vec<String> = texts.keys().cloned().collect();
        for file in files {
            if let Some(edit) = tidy::removal(texts, &symbol, &file, headers) {
                let change = settle(&gate, texts, &baseline, &symbol, edit, &mut BTreeSet::new())?;
                report.push(change);
            }
        }
    }
    Ok(report)
}

/// The gate's verdict on `edit`; a kept edit joins `texts`, and the symbols it absorbed join
/// `touched`.
fn settle(
    gate: &Gate<'_>,
    texts: &mut Texts,
    baseline: &Verdicts,
    symbol: &str,
    edit: Edit,
    touched: &mut BTreeSet<String>,
) -> Result<Change> {
    let verdict = gate.try_edit(&edit, texts, baseline)?;
    let (status, reason, changed) = match verdict {
        Verdict::Kept => (Status::Kept, None, Vec::new()),
        Verdict::Changed(changed) => (
            Status::Reverted,
            Some("a function's verdict changed".to_owned()),
            changed,
        ),
        Verdict::Failed(error) => (
            Status::Reverted,
            Some(format!("the build failed: {error}")),
            Vec::new(),
        ),
    };
    if status == Status::Kept {
        touched.extend(edit.consumed.iter().cloned());
        texts.extend(edit.texts);
    }
    Ok(Change {
        file: edit.file,
        line: edit.line,
        symbol: symbol.to_owned(),
        before: edit.before,
        after: edit.after,
        status,
        reason,
        changed,
    })
}

fn skipped(symbol: &str, file: &str, reason: String) -> Change {
    Change {
        file: file.to_owned(),
        line: 0,
        symbol: symbol.to_owned(),
        before: symbol.to_owned(),
        after: String::new(),
        status: Status::Skipped,
        reason: Some(reason),
        changed: Vec::new(),
    }
}
