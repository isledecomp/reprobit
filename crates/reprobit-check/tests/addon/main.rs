#![cfg(test)]
//! Behaviour of the checker's rewrites, proposals and equivalence, through the command
//! lines the `msvc-4x` binary took before it was removed, so each case it tested still runs.

mod equivalent;
mod exchange;
mod region;
mod rename;
mod schedule;

use std::path::{Path, PathBuf};

use object::write::{Mangling, Object, Relocation, StandardSection, Symbol, SymbolSection};
use object::{
    Architecture, BinaryFormat, Endianness, ObjectSection, ObjectSymbol, RelocationFlags,
    SymbolFlags, SymbolKind, SymbolScope,
};

/// An i386 COFF object holding `_f` with `code`, a `DIR32` relocation to
/// `_g` at each of `loads`, and, with `prologue`, FPO data for `_f`.
pub(crate) fn object(
    dir: &Path,
    name: &str,
    code: &[&[u8]],
    loads: &[u64],
    prologue: Option<u8>,
) -> PathBuf {
    entered(dir, name, code, loads, prologue, None)
}

/// `object`, with a data word that holds `_f`'s address plus `entry`, as a
/// table of places to jump to would.
pub(crate) fn entered(
    dir: &Path,
    name: &str,
    code: &[&[u8]],
    loads: &[u64],
    prologue: Option<u8>,
    entry: Option<u32>,
) -> PathBuf {
    let mut file = Object::new(BinaryFormat::Coff, Architecture::I386, Endianness::Little);
    file.set_mangling(Mangling::None);
    let text = file.section_id(StandardSection::Text);
    file.append_section_data(text, &code.concat(), 16);
    let function = file.add_symbol(Symbol {
        name: b"_f".to_vec(),
        value: 0,
        size: 0,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    let global = file.add_symbol(Symbol {
        name: b"_g".to_vec(),
        value: 0,
        size: 0,
        kind: SymbolKind::Data,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Undefined,
        flags: SymbolFlags::None,
    });
    for &offset in loads {
        file.add_relocation(
            text,
            Relocation {
                offset,
                symbol: global,
                addend: 0,
                flags: RelocationFlags::Coff {
                    typ: object::pe::IMAGE_REL_I386_DIR32,
                },
            },
        )
        .unwrap();
    }
    if let Some(entry) = entry {
        let data = file.section_id(StandardSection::Data);
        file.append_section_data(data, &entry.to_le_bytes(), 4);
        file.add_relocation(
            data,
            Relocation {
                offset: 0,
                symbol: function,
                addend: 0,
                flags: RelocationFlags::Coff {
                    typ: object::pe::IMAGE_REL_I386_DIR32,
                },
            },
        )
        .unwrap();
    }
    if let Some(prologue) = prologue {
        let fpo = file.add_section(Vec::new(), b".debug$F".to_vec(), object::SectionKind::Debug);
        let mut entry = vec![0; 16];
        entry[4] = u8::try_from(code.concat().len()).unwrap();
        entry[14] = prologue;
        file.append_section_data(fpo, &entry, 4);
        file.add_relocation(
            fpo,
            Relocation {
                offset: 0,
                symbol: function,
                addend: 0,
                flags: RelocationFlags::Coff {
                    typ: object::pe::IMAGE_REL_I386_DIR32NB,
                },
            },
        )
        .unwrap();
    }
    let path = dir.join(name);
    std::fs::write(&path, file.write().unwrap()).unwrap();
    path
}

/// `_f`'s bytes and the offsets of its relocations.
pub(crate) fn function(path: &Path) -> (Vec<u8>, Vec<u64>) {
    let bytes = std::fs::read(path).unwrap();
    let file = object::File::parse(&*bytes).unwrap();
    let symbol = object::Object::symbol_by_name(&file, "_f").unwrap();
    let section = object::Object::section_by_index(&file, symbol.section_index().unwrap()).unwrap();
    (
        section.data().unwrap().to_vec(),
        section.relocations().map(|(offset, _)| offset).collect(),
    )
}

/// What a command line printed, as the binary's process did.
#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) status: Status,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// Whether the command line succeeded.
#[derive(Debug)]
pub(crate) struct Status(bool);

impl Status {
    pub(crate) fn success(&self) -> bool {
        self.0
    }
}

/// Runs one command line of the removed binary against the checker:
/// `rewrite <object> <rewrite>...` (five words each, written back only when all succeed),
/// `propose <built> <reference> <symbol>` and `equivalent <built> <reference> <symbol>`.
pub(crate) fn addon(args: &[&str]) -> Output {
    match run(args) {
        Ok(stdout) => Output {
            status: Status(true),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        },
        Err(error) => Output {
            status: Status(false),
            stdout: Vec::new(),
            stderr: format!("{error:#}").into_bytes(),
        },
    }
}

fn run(args: &[&str]) -> anyhow::Result<String> {
    match args {
        ["rewrite", object, rewrites @ ..]
            if !rewrites.is_empty() && rewrites.len().is_multiple_of(5) =>
        {
            let mut bytes = std::fs::read(object)?;
            for rewrite in rewrites.chunks(5) {
                reprobit_check::rewrite(&mut bytes, rewrite)?;
            }
            std::fs::write(object, bytes)?;
            Ok(String::new())
        }
        ["propose", built, reference, symbol] => {
            let proposals = reprobit_check::propose(
                &std::fs::read(built)?,
                &std::fs::read(reference)?,
                symbol,
            )?;
            Ok(serde_json::to_string(&proposals)?)
        }
        ["equivalent", built, reference, symbol] => {
            let verdict = match reprobit_check::equivalent(
                &std::fs::read(built)?,
                &std::fs::read(reference)?,
                symbol,
            )? {
                None => serde_json::json!({ "equivalent": true }),
                Some(reason) => serde_json::json!({ "equivalent": false, "reason": reason }),
            };
            Ok(verdict.to_string())
        }
        _ => anyhow::bail!("usage: rewrite | propose | equivalent, then its arguments"),
    }
}
