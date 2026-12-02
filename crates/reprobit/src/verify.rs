//! Verification: a cold build from declared inputs only, then a literal
//! comparison of every target with its reference. This is the only path that
//! certifies a match, and the report it writes carries the whole evidence.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::addon::Addon;
use crate::binary::{self, Difference};
use crate::build::{self, StepReceipt};
use crate::catalog::Catalog;
use crate::digest;
use crate::failure::Usage;
use crate::project::{Loaded, Target};
use crate::score::{Grade, Scored};
use crate::tools;

/// The trust report. `reprobit report --json` and the MCP server return the same shape.
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    /// Project name.
    pub(crate) project: String,
    /// `true` when the project has a target and every target is byte-identical.
    pub(crate) identical: bool,
    /// The `rbit` version that ran the verification.
    pub(crate) rbit: &'static str,
    /// The compiler that produced the build.
    pub(crate) compiler: Compiler,
    /// Each `toolchain.tools` entry as installed.
    pub(crate) tools: Vec<Compiler>,
    /// How the compiler ran: `native`, `wine`, `wibo`, `docker`, or `subst`.
    pub(crate) runner: String,
    /// Every step's input and output digests, in run order.
    pub(crate) steps: Vec<StepReceipt>,
    /// One comparison per target.
    pub(crate) targets: Vec<Comparison>,
    /// Where each verified function's proof is written.
    pub(crate) matches: PathBuf,
    /// Graded functions and bytes, and the verified share of each.
    pub(crate) progress: Progress,
    /// Functions that do not match but an add-on proves compute what their reference does;
    /// never verified.
    pub(crate) equivalent: Vec<Equivalent>,
}

/// A function an add-on proves equivalent to its reference.
#[derive(Debug, Serialize)]
pub(crate) struct Equivalent {
    pub(crate) unit: String,
    pub(crate) name: String,
    /// The reference's size in bytes.
    pub(crate) size: usize,
    /// The add-on that proved it.
    pub(crate) addon: String,
}

/// Every function the cold build graded, and those this verification confirmed.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Progress {
    pub(crate) functions: usize,
    pub(crate) verified: usize,
    /// Reference bytes over every graded function.
    pub(crate) bytes: usize,
    pub(crate) verified_bytes: usize,
    /// Functions an add-on proves equivalent, counted apart from `verified`.
    pub(crate) equivalent: usize,
    pub(crate) equivalent_bytes: usize,
}

/// One verified function and what built it.
#[derive(Debug, Serialize)]
pub(crate) struct Match {
    pub(crate) unit: String,
    pub(crate) name: String,
    pub(crate) grade: Grade,
    pub(crate) size: usize,
    /// SHA-256 of the function's built bytes.
    pub(crate) sha256: String,
    /// The step's arguments as declared.
    pub(crate) args: Vec<String>,
}

/// The compiler as installed.
#[derive(Debug, Serialize)]
pub(crate) struct Compiler {
    pub(crate) id: String,
    pub(crate) version: String,
    /// Content digest of the install; `reprobit.lock` pins the same value.
    pub(crate) tree: String,
}

/// One target compared with its reference.
#[derive(Debug, Serialize)]
pub(crate) struct Comparison {
    pub(crate) id: String,
    pub(crate) identical: bool,
    pub(crate) size: usize,
    pub(crate) reference_size: usize,
    /// SHA-256 of the rebuilt file as the linker wrote it.
    pub(crate) artifact_sha256: String,
    /// SHA-256 of the reference as it is on disk.
    pub(crate) reference_sha256: String,
    /// Normalizations applied to both sides, and the fields they cleared.
    pub(crate) normalized: Vec<String>,
    pub(crate) normalized_fields: usize,
    /// Fields written into the artifact after the build, with their values.
    pub(crate) stamped: std::collections::BTreeMap<String, u32>,
    /// The first runs of differing bytes, after normalization.
    pub(crate) differences: Vec<Difference>,
}

/// Builds from scratch in `<state>/verify`, compares every target, and grades each function
/// with `grade` over the cold build directory.
///
/// # Errors
///
/// Fails with a usage error when the project declares no `[[target]]`, since a
/// verification that compares nothing must not read as a pass.
pub(crate) fn verify(
    loaded: &Loaded,
    grade: impl FnOnce(&Path) -> Result<Vec<Scored>>,
) -> Result<Report> {
    ensure!(
        !loaded.project.targets.is_empty(),
        Usage("no [[target]] in reprobit.toml: verify has nothing to compare".into())
    );
    let stage = loaded.state().join("verify");
    if stage.exists() {
        fs::remove_dir_all(&stage)?;
    }
    let built = build::run(loaded, &stage, false)?;
    let directory = built.stage.build();
    let targets = compare(loaded, &directory)?;
    // A project with no target proves nothing, so it never certifies a match.
    let identical = !targets.is_empty() && targets.iter().all(|target| target.identical);
    let graded = grade(&directory)?;
    let matches = proofs(loaded, &directory, &graded, identical)?;
    let catalog = Catalog::load()?;
    let equivalent = equivalents(loaded, &catalog, &directory, &graded)?;
    let progress = Progress {
        functions: graded.len(),
        verified: matches.len(),
        bytes: graded.iter().map(|item| item.reference_size).sum(),
        verified_bytes: matches.iter().map(|item| item.size).sum(),
        equivalent: equivalent.len(),
        equivalent_bytes: equivalent.iter().map(|item| item.size).sum(),
    };
    let tools = loaded
        .project
        .toolchain
        .tools
        .iter()
        .map(|id| {
            let installed = tools::find(&catalog, id)?
                .with_context(|| format!("{id} is not installed; run `rbit setup`"))?;
            Ok(receipt(&installed.receipt))
        })
        .collect::<Result<_>>()?;
    let report = Report {
        project: loaded.project.name.clone(),
        identical,
        rbit: env!("CARGO_PKG_VERSION"),
        compiler: receipt(&built.compiler.receipt),
        tools,
        runner: built.stage.mode().name().into(),
        steps: built.receipts,
        targets,
        matches: report_dir(loaded).join("matches.json"),
        progress,
        equivalent,
    };
    save(loaded, &report, &matches)?;
    Ok(report)
}

fn receipt(receipt: &tools::Receipt) -> Compiler {
    Compiler {
        id: receipt.id.clone(),
        version: receipt.version.clone(),
        tree: receipt.tree.clone(),
    }
}

/// The verified functions of `graded`: each exact one, and each reloc one once every target
/// is `identical`, since only the linked bytes settle where a relocation points.
fn proofs(
    loaded: &Loaded,
    directory: &Path,
    graded: &[Scored],
    identical: bool,
) -> Result<Vec<Match>> {
    let mut objects: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut matches = Vec::new();
    for item in graded {
        let verified = match item.grade {
            Grade::Exact => true,
            Grade::Reloc => identical,
            Grade::Different | Grade::Missing => false,
        };
        let Some(unit) = item.unit.as_deref().filter(|_| verified) else {
            continue;
        };
        let step = loaded
            .project
            .steps
            .iter()
            .find(|step| step.id == unit)
            .with_context(|| format!("no step {unit}"))?;
        let object = match objects.entry(unit) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let path = directory.join(step.object()?);
                entry.insert(
                    fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
                )
            }
        };
        let function = binary::function(object, &item.name)
            .with_context(|| format!("{} in step {unit}", item.name))?;
        matches.push(Match {
            unit: unit.to_owned(),
            name: item.name.clone(),
            grade: item.grade,
            size: item.reference_size,
            sha256: digest::bytes(&function.bytes),
            args: step.args.clone(),
        });
    }
    Ok(matches)
}

/// The functions of `graded` that do not match, in steps with a reference object, that an
/// add-on answering `equivalent` proves compute what their reference does.
fn equivalents(
    loaded: &Loaded,
    catalog: &Catalog,
    directory: &Path,
    graded: &[Scored],
) -> Result<Vec<Equivalent>> {
    let addons: Vec<Addon> = Addon::all(catalog, loaded)?
        .into_iter()
        .filter(|addon| addon.proves)
        .collect();
    let mut found = Vec::new();
    if addons.is_empty() {
        return Ok(found);
    }
    for item in graded.iter().filter(|item| item.grade == Grade::Different) {
        let Some(step) = loaded
            .project
            .steps
            .iter()
            .find(|step| item.unit.as_deref() == Some(step.id.as_str()))
        else {
            continue;
        };
        let Some(reference) = &step.reference_object else {
            continue;
        };
        let (built, reference) = (directory.join(step.object()?), loaded.root.join(reference));
        for addon in &addons {
            if addon
                .equivalent(&built, &reference, &item.name)
                .with_context(|| format!("{} in step {}", item.name, step.id))?
            {
                found.push(Equivalent {
                    unit: step.id.clone(),
                    name: item.name.clone(),
                    size: item.reference_size,
                    addon: addon.id().to_owned(),
                });
                break;
            }
        }
    }
    Ok(found)
}

/// Compares each target in `build` with its reference.
pub(crate) fn compare(loaded: &Loaded, build: &Path) -> Result<Vec<Comparison>> {
    loaded
        .project
        .targets
        .iter()
        .map(|target| compare_one(loaded, target, build))
        .collect()
}

fn compare_one(loaded: &Loaded, target: &Target, build: &Path) -> Result<Comparison> {
    let reference_path = loaded.root.join(&target.reference);
    let mut reference = fs::read(&reference_path).with_context(|| {
        format!(
            "place the original at {} (it is never committed or redistributed)",
            target.reference
        )
    })?;
    let reference_sha256 = digest::bytes(&reference);
    let mut normalized_fields = binary::normalize(&mut reference, &target.normalize)?;
    check_reference(target, &reference)?;
    let mut artifact = fs::read(build.join(&target.artifact))
        .with_context(|| format!("target {} was not built", target.id))?;
    let artifact_sha256 = digest::bytes(&artifact);
    normalized_fields += binary::normalize(&mut artifact, &target.normalize)?;
    Ok(Comparison {
        id: target.id.clone(),
        identical: artifact == reference,
        size: artifact.len(),
        reference_size: reference.len(),
        artifact_sha256,
        reference_sha256,
        normalized: target.normalize.clone(),
        normalized_fields,
        stamped: target.stamp.clone(),
        differences: binary::differences(&artifact, &reference, 16),
    })
}

/// Checks a reference, already normalized, against the target's pin.
pub(crate) fn check_reference(target: &Target, normalized: &[u8]) -> Result<()> {
    if let Some(expected) = &target.sha256 {
        let actual = digest::bytes(normalized);
        ensure!(
            *expected == actual,
            "{} has SHA-256 {actual} after normalization, but the project expects {expected}; is it the right original?",
            target.reference
        );
    }
    Ok(())
}

/// Where reports are written.
pub(crate) fn report_dir(loaded: &Loaded) -> PathBuf {
    loaded.state().join("reports")
}

fn save(loaded: &Loaded, report: &Report, matches: &[Match]) -> Result<()> {
    let directory = report_dir(loaded);
    fs::create_dir_all(&directory)?;
    fs::write(&report.matches, serde_json::to_string_pretty(matches)?)?;
    fs::write(
        directory.join("report.json"),
        serde_json::to_string_pretty(report)?,
    )?;
    fs::write(directory.join("report.html"), html(report)?)?;
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A self-contained page with the same facts as the JSON report.
fn html(report: &Report) -> Result<String> {
    let verdict = if report.identical {
        "Byte-identical"
    } else {
        "Different"
    };
    let mut rows = String::new();
    for target in &report.targets {
        let differences: Vec<String> = target
            .differences
            .iter()
            .map(|item| {
                escape(&format!(
                    "{:#x}+{} {}",
                    item.offset,
                    item.length,
                    item.section.as_deref().unwrap_or("")
                ))
            })
            .collect();
        let stamped: Vec<String> = target
            .stamped
            .iter()
            .map(|(name, value)| format!("{name} = {value:#x}"))
            .collect();
        writeln!(
            rows,
            "<tr><td>{}</td><td>{}</td><td>{} / {}</td><td><code>{}</code></td><td><code>{}</code></td><td>{} ({} fields)<br>{}</td><td>{}</td></tr>",
            escape(&target.id),
            if target.identical {
                "identical"
            } else {
                "different"
            },
            target.size,
            target.reference_size,
            target.artifact_sha256,
            target.reference_sha256,
            escape(&target.normalized.join(", ")),
            target.normalized_fields,
            escape(&stamped.join(", ")),
            differences.join("<br>"),
        )?;
    }
    let mut steps = String::new();
    for step in &report.steps {
        let list = |map: &std::collections::BTreeMap<String, String>| {
            map.iter()
                .map(|(path, sha)| format!("{} <code>{}</code>", escape(path), &sha[..16]))
                .collect::<Vec<_>>()
                .join("<br>")
        };
        writeln!(
            steps,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape(&step.step),
            list(&step.inputs),
            list(&step.outputs)
        )?;
    }
    Ok(format!(
        "<!doctype html><meta charset=utf-8><title>{name}: {verdict}</title>\
<style>body{{font:14px system-ui;margin:2rem;max-width:80rem}}td,th{{border-bottom:1px solid #ddd;padding:.3rem;text-align:left;vertical-align:top}}table{{border-collapse:collapse}}code{{font-size:12px}}</style>\
<h1>{name}: {verdict}</h1><p>Verified {verified} of {functions} functions, {verified_bytes} of {bytes} bytes.</p><p>Built from scratch by <b>{compiler} {version}</b> (content <code>{tree}</code>) under <b>{runner}</b>. \
The producer saw only the declared inputs below; references were read only by the comparison.</p>\
<h2>Targets</h2><table><tr><th>Target</th><th>Result</th><th>Size / reference</th><th>Rebuilt SHA-256</th><th>Reference SHA-256</th><th>Normalized / stamped</th><th>First differences</th></tr>{rows}</table>\
<h2>Steps</h2><table><tr><th>Step</th><th>Inputs</th><th>Outputs</th></tr>{steps}</table>\n",
        name = escape(&report.project),
        compiler = escape(&report.compiler.id),
        version = escape(&report.compiler.version),
        tree = report.compiler.tree,
        runner = report.runner,
        verified = report.progress.verified,
        functions = report.progress.functions,
        verified_bytes = report.progress.verified_bytes,
        bytes = report.progress.bytes,
    ))
}
