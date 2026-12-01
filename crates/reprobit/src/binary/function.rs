//! Pulling one function out of an object file.

use anyhow::{Context, Result};
use object::{Object, ObjectSection, ObjectSymbol};

/// A function's bytes and relocations, comparable across two object files.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Function {
    pub(crate) bytes: Vec<u8>,
    /// `(offset within the function, target symbol name)`.
    pub(crate) relocations: Vec<(u64, String)>,
    /// `(offset within the function, length)` of each field the linker patches,
    /// in the order of `relocations`.
    pub(crate) relocated: Vec<(usize, usize)>,
}

/// The defined function symbols of a COFF, ELF, or Mach-O object, in
/// symbol-table order, each name once.
pub(crate) fn functions(object_bytes: &[u8]) -> Result<Vec<String>> {
    let file = object::File::parse(object_bytes)?;
    let mut names: Vec<String> = Vec::new();
    for symbol in file.symbols() {
        if symbol.kind() != object::SymbolKind::Text || !symbol.is_definition() {
            continue;
        }
        let Ok(name) = symbol.name() else { continue };
        if !name.is_empty() && !name.starts_with('.') && !names.iter().any(|seen| seen == name) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// Extracts `symbol` from a COFF, ELF, or Mach-O object. Its extent runs to
/// the next symbol in the same section, or the section's end.
pub(crate) fn function(object_bytes: &[u8], symbol: &str) -> Result<Function> {
    locate(object_bytes, symbol).map(|(_, function)| function)
}

/// Like [`function`], with the file offset of the function's first byte.
pub(crate) fn locate(object_bytes: &[u8], symbol: &str) -> Result<(usize, Function)> {
    let file = object::File::parse(object_bytes)?;
    let found = file
        .symbols()
        .find(|item| item.name() == Ok(symbol))
        .with_context(|| format!("the object has no symbol {symbol}"))?;
    let index = found
        .section_index()
        .context("the symbol is not defined in a section")?;
    let section = file.section_by_index(index)?;
    let start = found.address() - section.address();
    let end = if found.size() > 0 {
        start + found.size()
    } else {
        file.symbols()
            .filter(|item| {
                // COFF line-number symbols mark places inside a function.
                !matches!(item.name(), Ok(".bf" | ".lf" | ".ef" | ".bb" | ".eb"))
                    && item.section_index() == Some(index)
                    && item.address() - section.address() > start
            })
            .map(|item| item.address() - section.address())
            .min()
            .unwrap_or(section.size())
    };
    let data = section.data()?;
    let bytes = data
        .get(usize::try_from(start)?..usize::try_from(end)?)
        .context("the symbol lies outside its section")?
        .to_vec();
    let mut relocations: Vec<(u64, String, usize)> = section
        .relocations()
        .filter(|(offset, _)| (start..end).contains(offset))
        .map(|(offset, relocation)| {
            let target = match relocation.target() {
                object::RelocationTarget::Symbol(target) => file
                    .symbol_by_index(target)
                    .ok()
                    .and_then(|item| item.name().ok().map(str::to_owned)),
                _ => None,
            };
            // A size of 0 means the format does not say; i386 and 32-bit
            // RISC relocations patch one 4-byte word.
            let width = match usize::from(relocation.size()) / 8 {
                0 => 4,
                bytes => bytes,
            };
            (offset - start, target.unwrap_or_default(), width)
        })
        .collect();
    relocations.sort();
    let relocated = relocations
        .iter()
        .map(|(offset, _, width)| Ok((usize::try_from(*offset)?, *width)))
        .collect::<Result<_>>()?;
    let relocations = relocations
        .into_iter()
        .map(|(offset, target, _)| (offset, target))
        .collect();
    let (file_start, _) = section
        .file_range()
        .context("the symbol's section has no bytes in the file")?;
    Ok((
        usize::try_from(file_start + start)?,
        Function {
            bytes,
            relocations,
            relocated,
        },
    ))
}
