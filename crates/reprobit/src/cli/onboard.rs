//! `rbit onboard`: a binary becomes a project skeleton.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use std::time::Duration;

use serde_json::{Value, json};

use super::Outcome;
use super::project::ignore_state;
use crate::catalog::Catalog;
use crate::onboard;
use crate::project::FILE;
use crate::runner::child;
use crate::scan::Draft;
use crate::tools;

/// Makes `dir` a project for `binary`, then, given a timeout in seconds, splits it.
pub(super) fn onboard(binary: &Path, dir: &Path, split: Option<u64>) -> Result<Outcome> {
    let manifest = dir.join(FILE);
    if manifest.exists() {
        bail!("{} already exists", manifest.display());
    }
    let bytes = fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    let file = binary
        .file_name()
        .with_context(|| format!("{} names no file", binary.display()))?
        .to_string_lossy()
        .into_owned();
    let recon = crate::scan::identify(&bytes);
    let reference = format!("reference/{file}");
    let catalog = Catalog::load()?;
    let draft = crate::scan::draft(
        &catalog,
        &reference,
        &crate::digest::bytes(&bytes),
        recon.format.as_ref().and_then(|format| format.platform),
        &recon.compilers,
    );

    let mut created: Vec<PathBuf> = Vec::new();
    let mut write = |relative: &str, contents: &[u8]| -> Result<()> {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, contents).with_context(|| format!("cannot write {}", path.display()))?;
        created.push(path);
        Ok(())
    };
    write(&reference, &bytes)?;
    write(FILE, draft.toml.as_bytes())?;
    write(
        "symbol_addrs.txt",
        onboard::symbol_addrs(&recon.symbols)?.as_bytes(),
    )?;
    write(
        "include/ctx.h",
        onboard::context(&file, &recon.symbols)?.as_bytes(),
    )?;
    let splitter = recon
        .format
        .as_ref()
        .and_then(|format| onboard::splitter(&catalog, format));
    match (splitter, &recon.format) {
        (Some("splat"), Some(format)) => write(
            "splat.yaml",
            onboard::splat(
                &draft.name,
                &reference,
                bytes.len(),
                format,
                draft
                    .compiler
                    .as_deref()
                    .and_then(|compiler| onboard::splat_compiler(&catalog, compiler)),
            )?
            .as_bytes(),
        )?,
        (Some("dtk"), _) => write("config.yml", onboard::dtk(&reference).as_bytes())?,
        _ => {}
    }
    ignore_state(dir)?;
    report(dir, &created, &draft, splitter, split)
}

/// The outcome of an onboard: what was created, what to do next, and, given a timeout in
/// seconds, the split run.
fn report(
    dir: &Path,
    created: &[PathBuf],
    draft: &Draft,
    splitter: Option<&str>,
    split: Option<u64>,
) -> Result<Outcome> {
    let mut next = Vec::new();
    if draft.compiler.is_none() {
        next.push(format!(
            "pick a compiler in {FILE}; no catalog compiler matched what the file names"
        ));
    }
    match splitter {
        Some("splat") => next.push("split with `rbit tool run splat split splat.yaml`".into()),
        Some("dtk") => {
            next.push("split with `rbit tool run dtk dol split config.yml split`".into());
        }
        _ => {}
    }
    next.push("add a [[step]] per compiler or linker run, then `rbit setup`".into());
    let mut text = String::new();
    for path in created {
        writeln!(text, "Created {}", path.display())?;
    }
    write!(text, "Next: {}", next.join("; "))?;
    let mut json = json!({
        "created": created,
        "name": draft.name,
        "candidates": draft.candidates,
        "next": next,
    });
    if let Some(compiler) = &draft.compiler {
        json["compiler"] = json!(compiler);
    }
    if let Some(splitter) = splitter {
        json["splitter"] = json!(splitter);
    }
    let mut ok = true;
    if let (Some(timeout), Some(tool)) = (split, splitter) {
        let ran = run_split(tool, dir, timeout)?;
        ok = ran["status"] == 0 && ran["timed_out"] == false;
        write!(
            text,
            "\nSplit with {tool}: {}",
            if ok { "done" } else { "failed" }
        )?;
        json["split"] = ran;
    }
    Ok(Outcome { ok, json, text })
}

/// Runs `tool`'s split in `dir`, stopped after `timeout` seconds: its arguments, exit status
/// and whether it ran out of time.
fn run_split(tool: &str, dir: &Path, timeout: u64) -> Result<Value> {
    let args: &[&str] = if tool == "dtk" {
        &["dol", "split", "config.yml", "split"]
    } else {
        &["split", "splat.yaml"]
    };
    let installed = tools::install(&Catalog::load()?, tool)?;
    let mut command = tools::launch(&tools::command(&installed, None)?);
    command.args(args).current_dir(dir);
    let output = child::run(command, None, Duration::from_secs(timeout))
        .with_context(|| format!("cannot start {tool}"))?;
    Ok(json!({
        "tool": tool,
        "args": args,
        "status": output.as_ref().and_then(|output| output.status.code()),
        "timed_out": output.is_none(),
        "log": output.map(|output| format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )),
    }))
}
