//! `rbit scan`: crypto constants, tagged imports, debug records, source names, and strings in a
//! binary.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::{Outcome, done};

pub(super) fn scan(binary: &Path, min: usize, limit: usize) -> Result<Outcome> {
    let bytes = fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    let scan = crate::scan::scan(&bytes, min, limit);
    let mut text = String::new();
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
    for item in &scan.strings {
        writeln!(
            text,
            "string  {:#x} {} {:?}",
            item.offset, item.encoding, item.text
        )?;
    }
    writeln!(
        text,
        "{} crypto constants; {} imports, {untagged} untagged; {} debug records; {} source files; {} of {} strings listed",
        scan.crypto.len(),
        scan.imports.len(),
        scan.debug.len(),
        scan.sources.len(),
        scan.strings.len(),
        scan.strings_total
    )?;
    Ok(done(serde_json::to_value(&scan)?, text))
}
