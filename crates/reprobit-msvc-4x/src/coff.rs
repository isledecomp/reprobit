//! The parts of an i386 COFF object the rewrites read and move: one
//! function's bytes, its relocations, and the offsets inside it that other
//! records point at, and the object rebuilt around new code for it.

use std::collections::BTreeSet;

mod replace;

use anyhow::{Context, Result, bail, ensure};
use reprobit_common::coff::{self as layout, LINE_NUMBER, RELOCATION, SYMBOL};
use reprobit_common::le;

/// `IMAGE_REL_I386_SECTION` holds a section number, not an address.
const SECTION_NUMBER: u16 = 0x0a;
/// Procedure records whose body holds the debug start, end, and length.
const PROCS: [u16; 6] = [0x0204, 0x0205, 0x100a, 0x100b, 0x110f, 0x1110];
/// Block records whose body holds a length at +8.
const BLOCKS: [u16; 2] = [0x0207, 0x1103];

fn u16_at(bytes: &[u8], at: usize) -> Result<u16> {
    le::u16_at(bytes, at).context("the object is truncated")
}

fn u32_at(bytes: &[u8], at: usize) -> Result<usize> {
    le::u32_usize(bytes, at).context("the object is truncated")
}

/// Relocations' offsets and the places they name.
type Targets = Vec<(usize, usize)>;

/// A section header's fields.
struct Section {
    /// File offset of the header.
    at: usize,
    name: String,
    size: usize,
    data: usize,
    relocations: usize,
    count: usize,
    lines: usize,
    line_count: usize,
}

/// A symbol table entry's fields.
struct Symbol {
    /// File offset of the entry.
    at: usize,
    name: String,
    value: usize,
    /// One-based section number; zero or negative for none.
    section: i16,
    kind: u16,
    class: u8,
    aux: u8,
}

/// A parsed object.
pub(crate) struct Coff<'a> {
    bytes: &'a [u8],
    sections: Vec<Section>,
    symbols: Vec<Option<Symbol>>,
}

/// A relocation inside the function.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Relocation {
    /// File offset of the relocation's table entry.
    pub(crate) entry: usize,
    /// Offset within the function.
    pub(crate) offset: usize,
    pub(crate) target: String,
    pub(crate) kind: u16,
}

/// One function located in an object.
pub(crate) struct Function {
    /// Zero-based index of the function's section.
    section: usize,
    /// File offset of the function's first byte.
    pub(crate) file: usize,
    /// Offset of the function's first byte within its section.
    pub(crate) start: usize,
    pub(crate) bytes: Vec<u8>,
    pub(crate) relocations: Vec<Relocation>,
    /// Offsets within the function that something outside its code names.
    pub(crate) barriers: BTreeSet<usize>,
    /// Offsets within the function that code or data outside it may enter,
    /// named by relocations from sections that are not debug records.
    pub(crate) entries: BTreeSet<usize>,
}

impl Function {
    /// The offsets within the function of its relocated fields.
    pub(crate) fn fields(&self) -> Vec<usize> {
        self.relocations
            .iter()
            .map(|relocation| relocation.offset)
            .collect()
    }
}

impl<'a> Coff<'a> {
    /// Parses an i386 COFF object.
    pub(crate) fn parse(bytes: &'a [u8]) -> Result<Self> {
        ensure!(
            u16_at(bytes, layout::MACHINE)? == layout::MACHINE_I386,
            "the object is not i386 COFF"
        );
        let (symbols_at, count) = (
            u32_at(bytes, layout::SYMBOL_TABLE)?,
            u32_at(bytes, layout::SYMBOL_COUNT)?,
        );
        let strings = symbols_at + count * SYMBOL;
        let text = |raw: &[u8]| {
            String::from_utf8_lossy(
                &raw[..raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len())],
            )
            .into_owned()
        };
        let string = |offset: usize| -> Result<String> {
            Ok(text(
                bytes
                    .get(strings + offset..)
                    .context("a name lies outside the string table")?,
            ))
        };
        let name = |at: usize| -> Result<String> {
            let raw = bytes.get(at..at + 8).context("the object is truncated")?;
            if raw[..4] == [0; 4] {
                string(u32_at(raw, 4)?)
            } else {
                Ok(text(raw))
            }
        };
        let sections = (0..usize::from(u16_at(bytes, layout::SECTION_COUNT)?))
            .map(|index| {
                let at = layout::section_header(bytes, index).context("the object is truncated")?;
                let flags = u32_at(bytes, at + layout::SECTION_FLAGS)?;
                ensure!(
                    flags & layout::RELOCATIONS_OVERFLOW == 0,
                    "a section has more relocations than COFF counts"
                );
                // A long section name is `/offset` into the string table.
                let short = name(at)?;
                let name = match short.strip_prefix('/').map(str::parse::<usize>) {
                    Some(Ok(offset)) => string(offset)?,
                    _ => short,
                };
                Ok(Section {
                    at,
                    name,
                    size: u32_at(bytes, at + layout::SECTION_SIZE)?,
                    data: u32_at(bytes, at + layout::SECTION_DATA)?,
                    relocations: u32_at(bytes, at + layout::SECTION_RELOCATIONS)?,
                    count: usize::from(u16_at(bytes, at + layout::SECTION_RELOCATION_COUNT)?),
                    lines: u32_at(bytes, at + layout::SECTION_LINES)?,
                    line_count: usize::from(u16_at(bytes, at + layout::SECTION_LINE_COUNT)?),
                })
            })
            .collect::<Result<_>>()?;
        let mut symbols = Vec::with_capacity(count);
        while symbols.len() < count {
            let at = symbols_at + symbols.len() * SYMBOL;
            let byte = |field: usize| -> Result<u8> {
                bytes
                    .get(at + field)
                    .copied()
                    .context("the object is truncated")
            };
            let aux = byte(layout::SYMBOL_AUX)?;
            symbols.push(Some(Symbol {
                at,
                name: name(at)?,
                value: u32_at(bytes, at + layout::SYMBOL_VALUE)?,
                section: i16::from_le_bytes(
                    u16_at(bytes, at + layout::SYMBOL_SECTION)?.to_le_bytes(),
                ),
                kind: u16_at(bytes, at + layout::SYMBOL_KIND)?,
                class: byte(layout::SYMBOL_CLASS)?,
                aux,
            }));
            // Auxiliary records take symbol indices but name nothing.
            symbols.extend((0..aux).map(|_| None));
        }
        Ok(Self {
            bytes,
            sections,
            symbols,
        })
    }

    fn symbol(&self, index: usize) -> Result<&Symbol> {
        self.symbols
            .get(index)
            .and_then(Option::as_ref)
            .context("a relocation names a missing symbol")
    }

    /// Each relocation of section `index` as `(entry, offset, symbol, kind)`.
    fn relocations(&self, index: usize) -> Result<Vec<(usize, usize, usize, u16)>> {
        let section = &self.sections[index];
        (0..section.count)
            .map(|item| {
                let entry = section.relocations + item * RELOCATION;
                Ok((
                    entry,
                    u32_at(self.bytes, entry + layout::RELOCATION_OFFSET)?,
                    u32_at(self.bytes, entry + layout::RELOCATION_SYMBOL)?,
                    u16_at(self.bytes, entry + layout::RELOCATION_KIND)?,
                ))
            })
            .collect()
    }

    /// Locates `name`. Its extent is the one [`layout::function_end`] gives,
    /// as `rbit` reads it.
    pub(crate) fn function(&self, name: &str) -> Result<Function> {
        let found = self
            .symbols
            .iter()
            .flatten()
            .find(|symbol| symbol.name == name)
            .with_context(|| format!("the object has no symbol {name}"))?;
        let number = found.section;
        let index = usize::try_from(number)
            .ok()
            .and_then(|number| number.checked_sub(1))
            .context("the symbol is not defined in a section")?;
        let section = self
            .sections
            .get(index)
            .context("the symbol names a missing section")?;
        let start = found.value;
        let others = self
            .symbols
            .iter()
            .flatten()
            .filter(|symbol| {
                symbol.section == number && !layout::marks_inside_function(&symbol.name)
            })
            .map(|symbol| symbol.value);
        let end = layout::function_end(
            start,
            layout::function_size(self.bytes, found.at),
            others,
            section.size,
        );
        let bytes = self
            .bytes
            .get(section.data + start..section.data + end)
            .context("the symbol lies outside its section")?
            .to_vec();
        let relocations = self
            .relocations(index)?
            .into_iter()
            .filter(|&(_, offset, ..)| (start..end).contains(&offset))
            .map(|(entry, offset, symbol, kind)| {
                Ok(Relocation {
                    entry,
                    offset: offset - start,
                    target: self.symbol(symbol)?.name.clone(),
                    kind,
                })
            })
            .collect::<Result<_>>()?;
        let mut function = Function {
            section: index,
            file: section.data + start,
            start,
            bytes,
            relocations,
            barriers: BTreeSet::new(),
            entries: BTreeSet::new(),
        };
        let inside = |offset: usize| (start < offset && offset < end).then(|| offset - start);
        // Line numbers: an address, or a symbol index where the line is 0.
        for line in (0..section.line_count).map(|item| section.lines + item * LINE_NUMBER) {
            if u16_at(self.bytes, line + 4)? != 0 {
                function.barriers.extend(inside(u32_at(self.bytes, line)?));
            }
        }
        for (other, targets) in self.targets(index, start, end)? {
            let header = &self.sections[other];
            function
                .barriers
                .extend(targets.iter().filter_map(|&(_, target)| inside(target)));
            if !header.name.starts_with(".debug") {
                function
                    .entries
                    .extend(targets.iter().filter_map(|&(_, target)| inside(target)));
            }
            let data = self.data(header)?;
            for (field, width, target) in extents(&header.name, data, &targets)? {
                function
                    .barriers
                    .extend(inside(target + read(data, field, width)?));
            }
        }
        Ok(function)
    }

    fn data(&self, header: &Section) -> Result<&[u8]> {
        self.bytes
            .get(header.data..header.data + header.size)
            .context("a section lies outside the object")
    }

    /// For each section with relocations to places in `start..=end` of
    /// section `index`, each such relocation's offset and the place it names,
    /// by symbol plus in-place addend.
    fn targets(&self, index: usize, start: usize, end: usize) -> Result<Vec<(usize, Targets)>> {
        let mut found = Vec::new();
        for (other, header) in self.sections.iter().enumerate() {
            let mut targets = Vec::new();
            for (_, offset, symbol, kind) in self.relocations(other)? {
                let symbol = self.symbol(symbol)?;
                if usize::try_from(symbol.section).ok() != Some(index + 1) || kind == SECTION_NUMBER
                {
                    continue;
                }
                let target = symbol.value + u32_at(self.bytes, header.data + offset)?;
                if (start..=end).contains(&target) {
                    targets.push((offset, target));
                }
            }
            if !targets.is_empty() {
                found.push((other, targets));
            }
        }
        Ok(found)
    }
}

/// The `width`-byte little-endian value at `at`.
fn read(data: &[u8], at: usize, width: usize) -> Result<usize> {
    match width {
        1 => Ok(usize::from(
            *data.get(at).context("the object is truncated")?,
        )),
        _ => u32_at(data, at),
    }
}

/// The fields of the debug records in section `name` that hold an offset
/// from a place `targets` names: each field's offset in `data`, its width,
/// and the place. `CodeView` 4 procedures hold their length and the offsets
/// where their debug range starts and ends, and blocks their length; FPO
/// data holds the procedure's size at +4 and its prologue's length at +14.
fn extents(
    name: &str,
    data: &[u8],
    targets: &[(usize, usize)],
) -> Result<Vec<(usize, usize, usize)>> {
    let mut extents = Vec::new();
    match name {
        ".debug$S" => {
            let mut at = match u32_at(data, 0)? {
                1 | 2 => 4,
                // A COMDAT function's own section holds records without a signature.
                first if first > 0xffff => 0,
                _ => bail!(
                    "the function's CodeView is not version 4, and only version 4 is kept in step"
                ),
            };
            while at + 4 <= data.len() {
                let next = at + 2 + usize::from(u16_at(data, at)?);
                let (kind, body) = (u16_at(data, at + 2)?, at + 4);
                if let Some(&(_, target)) = targets
                    .iter()
                    .find(|(offset, _)| (at..next).contains(offset))
                {
                    let fields: &[usize] = if PROCS.contains(&kind) {
                        &[12, 16, 20]
                    } else if BLOCKS.contains(&kind) {
                        &[8]
                    } else {
                        &[]
                    };
                    extents.extend(fields.iter().map(|field| (body + field, 4, target)));
                }
                at = next;
            }
        }
        ".debug$F" => {
            for &(offset, target) in targets {
                extents.extend([(offset + 4, 4, target), (offset + 14, 1, target)]);
            }
        }
        name if name.starts_with(".debug") => bail!(
            "{name} describes the function, and only CodeView 4 and FPO data are kept in step"
        ),
        _ => {}
    }
    Ok(extents)
}
