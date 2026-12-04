//! Functions carved out of a linked binary. A decomp project with no
//! per-object originals keeps one linked reference and a symbol map; the map
//! names each function's address and the binary supplies its bytes.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use object::{Object as _, ObjectSegment as _};

use crate::binary::Function;

/// Where one function lives in the linked binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) address: u64,
    /// Absent when the map does not say; the built function's length stands in.
    pub(crate) size: Option<u64>,
}

/// Function name to its place.
pub(crate) type SymbolMap = BTreeMap<String, Place>;

/// Reads a symbol map in either of two line formats: `name = 0xADDR; // size:0xNN`
/// (splat's `symbol_addrs.txt`, other `key:value` attributes ignored) or
/// `ADDR SIZE NAME` in hex. Blank lines and lines starting `#` or `//` are skipped.
pub(crate) fn parse(text: &str) -> Result<SymbolMap> {
    let mut map = SymbolMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let (name, place) = if line.contains('=') {
            splat(line)
        } else {
            plain(line)
        }
        .with_context(|| format!("symbol map line {}: {line:?}", index + 1))?;
        map.insert(name, place);
    }
    Ok(map)
}

/// `name = 0xADDR; // size:0xNN`
fn splat(line: &str) -> Result<(String, Place)> {
    let (name, rest) = line.split_once('=').context("no `=`")?;
    let (address, comment) = rest.split_once(';').unwrap_or((rest, ""));
    let size = comment
        .split_whitespace()
        .find_map(|word| word.strip_prefix("size:"))
        .map(|size| number(size, 10))
        .transpose()?;
    Ok((
        name.trim().to_owned(),
        Place {
            address: number(address.trim(), 10)?,
            size,
        },
    ))
}

/// `ADDR SIZE NAME`
fn plain(line: &str) -> Result<(String, Place)> {
    let mut words = line.split_whitespace();
    let (Some(address), Some(size), Some(name), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        bail!("expected `name = 0xADDR; // size:0xNN` or `ADDR SIZE NAME`");
    };
    Ok((
        name.to_owned(),
        Place {
            address: number(address, 16)?,
            size: Some(number(size, 16)?),
        },
    ))
}

/// `0x`-prefixed hex, else a number in `radix`.
fn number(text: &str, radix: u32) -> Result<u64> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => u64::from_str_radix(text, radix),
    }
    .with_context(|| format!("{text:?} is not a number"))
}

/// The `size` bytes at virtual address `address` of the linked binary, through its
/// program headers (or the segments its format has). The bytes carry no relocations.
pub(crate) fn carve(image: &object::File<'_>, address: u64, size: u64) -> Result<Function> {
    // An odd ARM address is Thumb code one byte below it, as an ARM symbol value marks it.
    let thumb = image.architecture() == object::Architecture::Arm && address & 1 == 1;
    let address = address & !u64::from(thumb);
    for segment in image.segments() {
        if let Some(bytes) = segment.data_range(address, size)? {
            return Ok(Function {
                bytes: bytes.to_vec(),
                relocations: Vec::new(),
                relocated: Vec::new(),
                thumb,
            });
        }
    }
    bail!("no loadable segment of the reference binary holds {size:#x} bytes at {address:#x}")
}

#[cfg(test)]
mod tests;
