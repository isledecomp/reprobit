//! `rbit scan`: format, crypto constants, tagged imports, debug records, source names, compilers,
//! symbols, and strings in a binary, and with `--draft` a proposed `reprobit.toml`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::{Outcome, done, shown};
use serde_json::Value;

use crate::catalog::Catalog;
use crate::scan::{Format, Scan};

pub(super) fn scan(binary: &Path, min: usize, limit: usize, draft: bool) -> Result<Outcome> {
    let bytes = fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    let scan = crate::scan::scan(&bytes, min, limit);
    let mut text = String::new();
    if let Some(format) = &scan.format {
        describe(format, &mut text)?;
    }
    for found in &scan.crypto {
        writeln!(
            text,
            "crypto  {:#x} {} ({})",
            found.offset, found.name, found.endian
        )?;
    }
    let mut untagged = 0;
    for import in &scan.imports {
        if import.tags.is_empty() {
            untagged += 1;
        } else {
            writeln!(
                text,
                "import  {}!{} [{}]",
                import.library,
                import.name,
                import.tags.join(", ")
            )?;
        }
    }
    for item in &scan.debug {
        let place = item.section.as_deref().unwrap_or_default();
        let version = item
            .version
            .map_or_else(String::new, |v| format!(" version {v}"));
        let said = item
            .text
            .as_ref()
            .map_or_else(String::new, |t| format!(" {t:?}"));
        writeln!(text, "debug   {} {place}{version}{said}", item.kind)?;
    }
    for name in &scan.sources {
        writeln!(text, "source  {name}")?;
    }
    for compiler in &scan.compilers {
        let version = compiler
            .version
            .as_ref()
            .map_or_else(String::new, |v| format!(" {v}"));
        writeln!(
            text,
            "compiler {}{version} ({}: {:?})",
            compiler.name, compiler.source, compiler.text
        )?;
    }
    for symbol in &scan.symbols {
        writeln!(
            text,
            "symbol  {:#x}+{:#x} {} {}{}",
            symbol.address,
            symbol.size,
            symbol.kind,
            symbol.name,
            shown(symbol.demangled.as_deref())
        )?;
    }
    for item in &scan.strings {
        writeln!(
            text,
            "string  {:#x} {} {:?}",
            item.offset, item.encoding, item.text
        )?;
    }
    writeln!(
        text,
        "{} crypto constants; {} imports, {untagged} untagged; {} debug records; {} source files; {} compilers; {} of {} symbols and {} of {} strings listed",
        scan.crypto.len(),
        scan.imports.len(),
        scan.debug.len(),
        scan.sources.len(),
        scan.compilers.len(),
        scan.symbols.len(),
        scan.symbols_total,
        scan.strings.len(),
        scan.strings_total
    )?;
    let mut value = serde_json::to_value(&scan)?;
    if draft {
        value["draft"] = drafted(binary, &bytes, &scan, &mut text)?;
    }
    Ok(done(value, text))
}

/// The `draft` for `binary`, also written to `text`.
fn drafted(binary: &Path, bytes: &[u8], scan: &Scan, text: &mut String) -> Result<Value> {
    let draft = crate::scan::draft(
        &Catalog::load()?,
        &binary.to_string_lossy(),
        &crate::digest::bytes(bytes),
        scan.format.as_ref().and_then(|format| format.platform),
        &scan.compilers,
    );
    let compiler = draft.compiler.as_deref().unwrap_or("none matched");
    writeln!(
        text,
        "draft   {} with compiler {compiler}; {} candidates\n{}",
        draft.name,
        draft.candidates.len(),
        draft.toml
    )?;
    Ok(serde_json::to_value(draft)?)
}

/// The `format` and `segment` lines for `format`.
fn describe(format: &Format, text: &mut String) -> Result<()> {
    let platform = format
        .platform
        .map_or_else(String::new, |name| format!(" for {name}"));
    let entry = format
        .entry
        .map_or_else(String::new, |entry| format!(", entry {entry:#x}"));
    writeln!(
        text,
        "format  {} {} {}-endian{platform}{entry}",
        format.kind, format.arch, format.endian
    )?;
    for segment in &format.segments {
        let address = segment
            .address
            .map_or_else(String::new, |address| format!(" at {address:#x}"));
        writeln!(
            text,
            "segment {} {:#x}+{:#x}{address}",
            segment.name, segment.offset, segment.size
        )?;
    }
    Ok(())
}
