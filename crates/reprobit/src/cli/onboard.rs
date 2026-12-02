//! `rbit onboard`: a binary becomes a project skeleton.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::json;

use super::project::ignore_state;
use super::{Outcome, done};
use crate::catalog::Catalog;
use crate::onboard;
use crate::project::FILE;

pub(super) fn onboard(binary: &Path, dir: &Path) -> Result<Outcome> {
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
    let draft = crate::scan::draft(
        &Catalog::load()?,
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
    let splitter = recon.format.as_ref().and_then(onboard::splitter);
    match (splitter, &recon.format) {
        (Some("splat"), Some(format)) => write(
            "splat.yaml",
            onboard::splat(
                &draft.name,
                &reference,
                bytes.len(),
                format,
                draft.compiler.as_deref(),
            )?
            .as_bytes(),
        )?,
        (Some("dtk"), _) => write("config.yml", onboard::dtk(&reference).as_bytes())?,
        _ => {}
    }
    ignore_state(dir)?;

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
    for path in &created {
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
    Ok(done(json, text))
}
