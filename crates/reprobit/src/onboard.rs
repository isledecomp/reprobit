//! The files `rbit onboard` writes beside a project: a splat symbol map, an m2ctx-style
//! context, and the config of the splitter the platform needs.

use std::fmt::Write as _;

use anyhow::Result;

use crate::scan::{Format, Symbol};

/// The splitter a platform needs, if any: `splat` for the MIPS consoles it splits, `dtk`
/// for a GC or Wii DOL.
pub(crate) fn splitter(format: &Format) -> Option<&'static str> {
    match format.platform {
        Some("n64" | "ps1" | "ps2" | "psp") => Some("splat"),
        Some("gc_wii") if format.kind == "dol" => Some("dtk"),
        _ => None,
    }
}

/// A name splat's `symbol_addrs.txt` can hold: one word, free of its `=` and `;`.
fn mappable(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || c == '=' || c == ';')
}

/// `symbols` as splat's `symbol_addrs.txt`, which `reference-symbols` also reads.
pub(crate) fn symbol_addrs(symbols: &[Symbol]) -> Result<String> {
    let mut text = String::new();
    for symbol in symbols.iter().filter(|symbol| mappable(&symbol.name)) {
        let kind = if symbol.kind == "function" {
            "type:func "
        } else {
            ""
        };
        writeln!(
            text,
            "{} = {:#x}; // {kind}size:{:#x}",
            symbol.name, symbol.address, symbol.size
        )?;
    }
    Ok(text)
}

/// A C identifier.
fn identifier(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A context for m2c and decomp.me, as m2ctx gives them: one declaration per symbol with a C
/// name, functions without a prototype and data as bytes of its size.
pub(crate) fn context(source: &str, symbols: &[Symbol]) -> Result<String> {
    let mut text = format!(
        "/* Context for m2c and decomp.me, from the symbols {source} defines. Replace each\n * declaration with its real type as the decompilation learns it. */\n"
    );
    for symbol in symbols.iter().filter(|symbol| identifier(&symbol.name)) {
        if symbol.kind == "function" {
            writeln!(text, "void {}();", symbol.name)?;
        } else if symbol.size == 0 {
            writeln!(text, "extern unsigned char {}[];", symbol.name)?;
        } else {
            writeln!(
                text,
                "extern unsigned char {}[{}];",
                symbol.name, symbol.size
            )?;
        }
    }
    Ok(text)
}

/// splat's `compiler` option for a catalog compiler, where splat names it.
fn splat_compiler(compiler: &str) -> Option<&'static str> {
    let name = compiler.rsplit('/').next().unwrap_or(compiler);
    [
        ("ee-gcc", "EEGCC"),
        ("kmc", "KMC"),
        ("ido", "IDO"),
        ("psyq", "PSYQ"),
        ("gcc", "GCC"),
    ]
    .into_iter()
    .find(|(stem, _)| name.contains(stem))
    .map(|(_, option)| option)
}

/// splat's config for `reference`, a file of `len` bytes in `format`, built by `compiler`:
/// one `code` segment per text section and one `data` segment per data section, by offset.
pub(crate) fn splat(
    name: &str,
    reference: &str,
    len: usize,
    format: &Format,
    compiler: Option<&str>,
) -> Result<String> {
    let platform = format.platform.unwrap_or_default();
    let mut text = format!(
        "# Written by `rbit onboard`. Run `splat split splat.yaml`, then check each segment.\n\
         name: {name}\noptions:\n  basename: {name}\n  target_path: {reference}\n  base_path: .\n  platform: {platform}\n"
    );
    if let Some(option) = compiler.and_then(splat_compiler) {
        writeln!(text, "  compiler: {option}")?;
    }
    text.push_str(
        "  asm_path: asm\n  src_path: src\n  build_path: build\n  symbol_addrs_path: symbol_addrs.txt\nsegments:\n",
    );
    let mut segments: Vec<_> = format
        .segments
        .iter()
        .filter_map(|segment| {
            let kind = if segment.name.contains("text") {
                "code"
            } else if segment.name.contains("data") {
                "data"
            } else {
                return None;
            };
            Some((segment, kind))
        })
        .collect();
    segments.sort_by_key(|(segment, _)| segment.offset);
    if format.kind == "n64" {
        write!(
            text,
            "  - [0x0, header, header]\n  - [0x40, bin, ipl3]\n  - name: main\n    type: code\n    start: 0x1000\n    vram: {:#x}\n    subsegments:\n      - [0x1000, asm]\n",
            format.entry.unwrap_or_default()
        )?;
    }
    for (segment, kind) in segments {
        let part = if kind == "code" { "asm" } else { "data" };
        write!(
            text,
            "  - name: {}\n    type: {kind}\n    start: {:#x}\n    vram: {:#x}\n    subsegments:\n      - [{:#x}, {part}]\n",
            segment.name.trim_start_matches('.'),
            segment.offset,
            segment.address.unwrap_or_default(),
            segment.offset
        )?;
    }
    writeln!(text, "  - [{len:#x}]")?;
    Ok(text)
}

/// dtk's config for the DOL `reference`.
pub(crate) fn dtk(reference: &str) -> String {
    format!(
        "# Written by `rbit onboard`. Run `dtk dol split config.yml split`.\nobject: {reference}\n"
    )
}
