//! Replacing a function's code in an object, and moving everything that
//! names a place at or after it.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use reprobit_common::coff as layout;
use reprobit_common::coff::{LINE_NUMBER, SYMBOL};
use reprobit_common::le;

use super::{Coff, Function, extents, read, u16_at, u32_at};

/// Relocation types whose field holds an in-place addend to a symbol's
/// address: `DIR32`, `DIR32NB`, `SECREL`, and `REL32`.
const ADDRESSED: [u16; 4] = [0x06, 0x07, 0x0b, 0x14];

impl Coff<'_> {
    /// The object with `function`'s code replaced by `code`. `place` maps
    /// each offset within the function where an instruction starts, and its
    /// end, to its new offset, and `fields` maps each relocated field's.
    /// Whatever names a place in or after the function moves with it:
    /// relocations, line numbers, symbols, section sizes and file pointers,
    /// relocation addends, `CodeView` 4 procedure and block extents, and
    /// FPO sizes.
    pub(crate) fn replace(
        &self,
        function: &Function,
        code: &[u8],
        place: &BTreeMap<usize, usize>,
        fields: &BTreeMap<usize, usize>,
    ) -> Result<Vec<u8>> {
        let cut = function.file + function.bytes.len();
        let mut new = Moved {
            function,
            length: code.len(),
            place,
            fields,
            bytes: [&self.bytes[..function.file], code, &self.bytes[cut..]].concat(),
        };
        new.update(layout::SYMBOL_TABLE, 4, Moved::pointer, self.bytes)?;
        let own = &self.sections[function.section];
        for (index, section) in self.sections.iter().enumerate() {
            for field in [
                layout::SECTION_DATA,
                layout::SECTION_RELOCATIONS,
                layout::SECTION_LINES,
            ] {
                new.update(section.at + field, 4, Moved::pointer, self.bytes)?;
            }
            if index == function.section {
                new.update(
                    section.at + layout::SECTION_SIZE,
                    4,
                    Moved::grow,
                    self.bytes,
                )?;
            }
        }
        for (entry, offset, ..) in self.relocations(function.section)? {
            let moved = size(new.relocated(offset)?)?;
            new.put(entry, 4, moved)?;
        }
        for line in (0..own.line_count).map(|item| own.lines + item * LINE_NUMBER) {
            if u16_at(self.bytes, line + 4)? != 0 {
                new.update(line, 4, Moved::at, self.bytes)?;
            }
        }
        for symbol in self.symbols.iter().flatten() {
            if usize::try_from(symbol.section).ok() != Some(function.section + 1) {
                continue;
            }
            // `.lf` holds the function's count of lines, not a place.
            if symbol.value > function.start && !(symbol.class == 101 && symbol.name == ".lf") {
                new.update(symbol.at + layout::SYMBOL_VALUE, 4, Moved::at, self.bytes)?;
            }
            let aux = symbol.at + SYMBOL;
            if symbol.aux > 0 && symbol.class == 3 && symbol.value == 0 && symbol.name == own.name {
                new.update(aux, 4, Moved::grow, self.bytes)?;
            } else if symbol.aux > 0 && symbol.kind >> 4 == 2 && symbol.value == function.start {
                if u32_at(self.bytes, aux + 4)? != 0 {
                    new.update(aux + 4, 4, Moved::grow, self.bytes)?;
                }
                new.update(aux + 8, 4, Moved::pointer, self.bytes)?;
            }
        }
        self.readdress(&mut new)?;
        Ok(new.bytes)
    }

    /// Moves the in-place addends of relocations to places in the replaced
    /// function's section, and the extents debug records hold from them.
    fn readdress(&self, new: &mut Moved<'_>) -> Result<()> {
        let function = new.function;
        let (start, end) = (function.start, function.start + function.bytes.len());
        for (index, section) in self.sections.iter().enumerate() {
            for (_, offset, symbol, kind) in self.relocations(index)? {
                let symbol = self.symbol(symbol)?;
                if usize::try_from(symbol.section).ok() != Some(function.section + 1)
                    || !ADDRESSED.contains(&kind)
                {
                    continue;
                }
                let field = section.data + offset;
                let addend = i64::from(le::signed(u32::try_from(u32_at(self.bytes, field)?)?));
                let Ok(target) = usize::try_from(i64::try_from(symbol.value)? + addend) else {
                    continue;
                };
                if target < start {
                    continue;
                }
                let moved = i64::try_from(new.at(target)?)? - i64::try_from(new.at(symbol.value)?)?;
                new.put(
                    field,
                    4,
                    u32::from_le_bytes(i32::try_from(moved)?.to_le_bytes()),
                )?;
            }
        }
        for (other, targets) in self.targets(function.section, start, end)? {
            let header = &self.sections[other];
            let data = self.data(header)?;
            for (field, width, target) in extents(&header.name, data, &targets)? {
                let extent = new.at(target + read(data, field, width)?)? - new.at(target)?;
                new.put(header.data + field, width, size(extent)?)?;
            }
        }
        Ok(())
    }
}

fn size(value: usize) -> Result<u32> {
    u32::try_from(value).context("the object outgrows COFF")
}

/// An object being written with a function's code replaced, and where each
/// place in the old object lies in it.
struct Moved<'a> {
    function: &'a Function,
    /// The new code's length.
    length: usize,
    place: &'a BTreeMap<usize, usize>,
    fields: &'a BTreeMap<usize, usize>,
    bytes: Vec<u8>,
}

impl Moved<'_> {
    /// An offset after the function, moved by its change in length.
    fn grow(&self, value: usize) -> Result<usize> {
        (value + self.length)
            .checked_sub(self.function.bytes.len())
            .context("the function would shrink past an offset after it")
    }

    /// A file pointer, which moves when it lies after the function.
    fn pointer(&self, value: usize) -> Result<usize> {
        if value != 0 && value >= self.function.file + self.function.bytes.len() {
            self.grow(value)
        } else {
            Ok(value)
        }
    }

    /// A section offset as the new object has it.
    fn at(&self, offset: usize) -> Result<usize> {
        let (start, end) = (
            self.function.start,
            self.function.start + self.function.bytes.len(),
        );
        if offset < start {
            Ok(offset)
        } else if offset <= end {
            self.place
                .get(&(offset - start))
                .map(|&new| start + new)
                .with_context(|| {
                    format!(
                        "something names {:#x}, inside an instruction that moves",
                        offset - start
                    )
                })
        } else {
            self.grow(offset)
        }
    }

    /// The new section offset of a relocation at section offset `offset`,
    /// which moves with its field when it lies in the function.
    fn relocated(&self, offset: usize) -> Result<usize> {
        let start = self.function.start;
        if (start..start + self.function.bytes.len()).contains(&offset) {
            self.fields
                .get(&(offset - start))
                .map(|&new| start + new)
                .context("a relocated field has no new place")
        } else {
            self.at(offset)
        }
    }

    /// A file offset as the new object has it.
    fn file(&self, offset: usize) -> Result<usize> {
        let function = self.function;
        if offset < function.file {
            Ok(offset)
        } else if offset < function.file + function.bytes.len() {
            self.fields
                .get(&(offset - function.file))
                .map(|&new| function.file + new)
                .context("a relocated field has no new place")
        } else {
            self.grow(offset)
        }
    }

    /// Writes `value` to the `width`-byte field at old file offset `offset`.
    fn put(&mut self, offset: usize, width: usize, value: u32) -> Result<()> {
        let offset = self.file(offset)?;
        ensure!(
            width == 4 || value < 1 << (8 * width),
            "a debug record's field cannot hold the function's new extent"
        );
        self.bytes
            .get_mut(offset..offset + width)
            .context("the object is truncated")?
            .copy_from_slice(&value.to_le_bytes()[..width]);
        Ok(())
    }

    /// Rewrites the field at old file offset `offset` from its value in
    /// `old` through `change`.
    fn update(
        &mut self,
        offset: usize,
        width: usize,
        change: fn(&Self, usize) -> Result<usize>,
        old: &[u8],
    ) -> Result<()> {
        let value = size(change(self, read(old, offset, width)?)?)?;
        self.put(offset, width, value)
    }
}
