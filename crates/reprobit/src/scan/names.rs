//! What a binary names: the symbols it defines, and the compilers that built it, from
//! `.comment` lines, DWARF producers, a PE's Rich header and the strings it holds.

use gimli::{DW_AT_producer, EndianSlice, RunTimeEndian};
use object::{Object as _, ObjectSection as _, ObjectSymbol as _, SymbolKind};
use serde::Serialize;

/// One defined function or data symbol.
#[derive(Debug, Serialize)]
pub(crate) struct Symbol {
    pub(crate) name: String,
    /// The name as the language writes it, when the symbol is mangled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) demangled: Option<String>,
    pub(crate) address: u64,
    pub(crate) size: u64,
    /// `function` or `data`.
    pub(crate) kind: &'static str,
}

/// One compiler the file names.
#[derive(Debug, Serialize)]
pub(crate) struct Compiler {
    /// The catalog family, such as `gcc` or `mwcc`.
    pub(crate) name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
    /// `comment`, `dwarf`, `rich` or `string`.
    pub(crate) source: &'static str,
    /// The text that names it.
    pub(crate) text: String,
}

/// The function and data symbols the file defines, by address then name.
pub(crate) fn symbols(file: Option<&object::File<'_>>) -> Vec<Symbol> {
    let Some(file) = file else {
        return Vec::new();
    };
    let mut found: Vec<Symbol> = file
        .symbols()
        .filter(object::ObjectSymbol::is_definition)
        .filter_map(|symbol| {
            let kind = match symbol.kind() {
                SymbolKind::Text => "function",
                SymbolKind::Data => "data",
                _ => return None,
            };
            let name = symbol.name().ok().filter(|name| !name.is_empty())?;
            Some(Symbol {
                demangled: crate::demangle::readable(name),
                name: name.to_owned(),
                address: symbol.address(),
                size: symbol.size(),
                kind,
            })
        })
        .collect();
    found.sort_by(|a, b| (a.address, &a.name).cmp(&(b.address, &b.name)));
    found
}

/// Texts that name a compiler family, matched as substrings.
const FAMILIES: &[(&str, &str)] = &[
    ("GCC", "gcc"),
    ("GNU C", "gcc"),
    ("clang", "clang"),
    ("Metrowerks", "mwcc"),
    ("CodeWarrior", "mwcc"),
    ("MIPSpro", "ido"),
    ("SN Systems", "sn"),
    ("ProDG", "sn"),
    ("Psy-Q", "psyq"),
    ("PsyQ", "psyq"),
    ("WATCOM", "watcom"),
    ("Borland C++", "borland"),
    ("Microsoft (R) 32-bit C/C++", "msvc"),
    ("Microsoft Visual C++", "msvc"),
    ("Green Hills", "ghs"),
    ("ARM C Compiler", "armcc"),
    ("ARM Compiler", "armcc"),
];

/// The family `text` names, if any.
fn family(text: &str) -> Option<&'static str> {
    FAMILIES
        .iter()
        .find(|(needle, _)| text.contains(needle))
        .map(|&(_, name)| name)
}

/// The first word of `text` that starts with a digit, without trailing punctuation.
fn version(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .map(|word| word.trim_end_matches([')', ',', ';']).to_owned())
}

/// Each compiler the file names, each text once, from `.comment`, DWARF, the Rich header,
/// then `strings`.
pub(crate) fn compilers(
    bytes: &[u8],
    file: Option<&object::File<'_>>,
    strings: impl Iterator<Item = String>,
) -> Vec<Compiler> {
    let mut texts: Vec<(&'static str, String)> = Vec::new();
    if let Some(file) = file {
        if let Some(section) = file.section_by_name(".comment") {
            for line in section.data().unwrap_or_default().split(|&byte| byte == 0) {
                texts.push(("comment", String::from_utf8_lossy(line).trim().to_owned()));
            }
        }
        texts.extend(producers(file).into_iter().map(|text| ("dwarf", text)));
    }
    let mut found = Vec::new();
    add(&mut found, texts);
    found.extend(rich(bytes));
    add(&mut found, strings.map(|text| ("string", text)));
    found
}

/// Adds each `(source, text)` that names a compiler and is not listed yet.
fn add(found: &mut Vec<Compiler>, texts: impl IntoIterator<Item = (&'static str, String)>) {
    for (source, text) in texts {
        let Some(name) = family(&text) else { continue };
        if found.iter().any(|item| item.text == text) {
            continue;
        }
        found.push(Compiler {
            name,
            version: version(&text),
            source,
            text,
        });
    }
}

/// The `DW_AT_producer` of each DWARF unit; a unit that cannot be read ends the walk.
fn producers(file: &object::File<'_>) -> Vec<String> {
    let endian = if file.is_little_endian() {
        RunTimeEndian::Little
    } else {
        RunTimeEndian::Big
    };
    let Ok(dwarf) = gimli::Dwarf::load(|id| -> Result<_, gimli::Error> {
        let data = file
            .section_by_name(id.name())
            .and_then(|section| section.data().ok())
            .unwrap_or_default();
        Ok(EndianSlice::new(data, endian))
    }) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut units = dwarf.units();
    while let Ok(Some(header)) = units.next() {
        let Ok(unit) = dwarf.unit(header) else { break };
        let mut entries = unit.entries();
        let Ok(Some(root)) = entries.next_dfs() else {
            continue;
        };
        if let Some(value) = root.attr_value(DW_AT_producer)
            && let Ok(text) = dwarf.attr_string(&unit, value)
        {
            found.push(String::from_utf8_lossy(text.slice()).trim().to_owned());
        }
    }
    found
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The entries of an MZ file's Rich header: XOR-masked `(product << 16 | build, count)`
/// pairs between `DanS` and three padding words, and `Rich` and the mask.
fn rich(bytes: &[u8]) -> Vec<Compiler> {
    let entries = || -> Option<Vec<Compiler>> {
        if bytes.get(..2)? != b"MZ" {
            return None;
        }
        let header = usize::try_from(word(bytes, 0x3c)?).ok()?.min(bytes.len());
        let rich = (0x40..header.saturating_sub(4))
            .step_by(4)
            .find(|&at| bytes.get(at..at + 4) == Some(b"Rich"))?;
        let key = word(bytes, rich + 4)?;
        let dans = u32::from_le_bytes(*b"DanS");
        let start = (0x40..rich)
            .step_by(4)
            .find(|&at| word(bytes, at).is_some_and(|value| value ^ key == dans))?;
        (start + 16..rich)
            .step_by(8)
            .map(|at| {
                let (id, count) = (word(bytes, at)? ^ key, word(bytes, at + 4)? ^ key);
                let (product, build) = (id >> 16, id & 0xffff);
                Some(Compiler {
                    name: "msvc",
                    version: Some(build.to_string()),
                    source: "rich",
                    text: format!("product {product} build {build} count {count}"),
                })
            })
            .collect()
    };
    entries().unwrap_or_default()
}
