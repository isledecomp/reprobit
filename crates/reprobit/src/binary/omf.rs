//! A reader for OMF-86 objects, the format of the MS-DOS catalog compilers, which `object`
//! has no reader for. It keeps what the decoders need: each segment's bytes, the public
//! names with their offsets, and each fixup of a segment as a relocation. Record layouts
//! follow the TIS Portable Formats Specification 1.1, "Relocatable Object Module Format".

use anyhow::{Context, Result, bail, ensure};

/// A segment larger than this is a malformed object, not a program: the 32-bit record
/// forms allow 4 GiB and a hostile offset would otherwise allocate it.
const MAX_SEGMENT: usize = 1 << 24;

/// Nested `LIDATA` blocks deeper than this are refused.
const MAX_DEPTH: usize = 16;

const THEADR: u8 = 0x80;
const LHEADR: u8 = 0x82;
const MODEND: u8 = 0x8a;
const EXTDEF: u8 = 0x8c;
const PUBDEF: u8 = 0x90;
const LNAMES: u8 = 0x96;
const SEGDEF: u8 = 0x98;
const GRPDEF: u8 = 0x9a;
const FIXUPP: u8 = 0x9c;
const LEDATA: u8 = 0xa0;
const LIDATA: u8 = 0xa2;
const COMDEF: u8 = 0xb0;
const LEXTDEF: u8 = 0xb4;
const LPUBDEF: u8 = 0xb6;
const LCOMDEF: u8 = 0xb8;
const CEXTDEF: u8 = 0xbc;
const LLNAMES: u8 = 0xca;

/// An OMF object: its segments and public names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Module {
    pub(crate) segments: Vec<Segment>,
    pub(crate) publics: Vec<Public>,
}

/// One `SEGDEF` with the bytes its `LEDATA` and `LIDATA` records place.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) name: String,
    pub(crate) class: String,
    /// The bytes up to the highest one placed; a gap no record fills reads as zero.
    pub(crate) data: Vec<u8>,
    /// Sorted by offset.
    pub(crate) fixups: Vec<Fixup>,
}

impl Segment {
    /// Whether the segment holds code: class `CODE`, or a `_TEXT` name.
    pub(crate) fn is_code(&self) -> bool {
        self.class.to_ascii_uppercase().ends_with("CODE")
            || self.name.to_ascii_uppercase().ends_with("_TEXT")
    }
}

/// A public name defined in a segment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Public {
    pub(crate) name: String,
    /// Index into [`Module::segments`].
    pub(crate) segment: usize,
    pub(crate) offset: usize,
}

/// A field of a segment the linker patches.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fixup {
    /// Offset of the field within its segment.
    pub(crate) offset: usize,
    /// Bytes the location type patches.
    pub(crate) width: usize,
    /// The name of the segment, group or external the fixup targets.
    pub(crate) target: String,
}

/// Whether `bytes` start as an OMF object: a `THEADR` or `LHEADR` record whose length
/// agrees with the module name it holds. No other format the catalog reads starts so.
pub(crate) fn is_omf(bytes: &[u8]) -> bool {
    match bytes {
        [THEADR | LHEADR, low, high, name, ..] => {
            usize::from(u16::from_le_bytes([*low, *high])) == usize::from(*name) + 2
        }
        _ => false,
    }
}

/// A reader over the bytes of one record.
struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        ensure!(count <= self.data.len(), "a record is cut short");
        let (head, rest) = self.data.split_at(count);
        self.data = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn word(&mut self) -> Result<usize> {
        let bytes = self.take(2)?;
        Ok(usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
    }

    fn dword(&mut self) -> Result<usize> {
        let bytes = self.take(4)?;
        let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        usize::try_from(value).context("a 32-bit field does not fit")
    }

    /// A 16-bit field, or a 32-bit one in the odd record types.
    fn number(&mut self, wide: bool) -> Result<usize> {
        if wide { self.dword() } else { self.word() }
    }

    /// A 1- or 2-byte index; 0 means none.
    fn index(&mut self) -> Result<usize> {
        let first = self.byte()?;
        if first & 0x80 == 0 {
            Ok(usize::from(first))
        } else {
            Ok((usize::from(first & 0x7f) << 8) | usize::from(self.byte()?))
        }
    }

    /// A length-prefixed name.
    fn name(&mut self) -> Result<String> {
        let length = usize::from(self.byte()?);
        Ok(String::from_utf8_lossy(self.take(length)?).into_owned())
    }
}

/// The data record the next `FIXUPP` records patch.
struct Placed {
    segment: usize,
    offset: usize,
    /// An `LIDATA` record: its fixups act before expansion and are not kept.
    iterated: bool,
}

/// The one-based `index` in `list`.
fn nth<'a, T>(list: &'a [T], index: usize, what: &str) -> Result<&'a T> {
    index
        .checked_sub(1)
        .and_then(|position| list.get(position))
        .with_context(|| format!("{what} index {index} is past its list"))
}

/// Reads the OMF object `bytes`.
///
/// # Errors
///
/// Fails when a record is cut short, an index points past its list, a fixup comes before
/// any data record, or a field uses a form this reader does not know.
pub(crate) fn parse(bytes: &[u8]) -> Result<Module> {
    read(bytes).context("cannot read the OMF object")
}

fn read(mut rest: &[u8]) -> Result<Module> {
    let mut reader = Reader::default();
    while let [kind, low, high, tail @ ..] = rest {
        let length = usize::from(u16::from_le_bytes([*low, *high]));
        ensure!(
            (1..=tail.len()).contains(&length),
            "a record of type {kind:#04x} is cut short"
        );
        // The last byte is the checksum, which some compilers leave 0.
        let (body, after) = tail.split_at(length);
        rest = after;
        let mut cursor = Cursor {
            data: &body[..length - 1],
        };
        let wide = kind & 1 == 1;
        let kind = kind & !1;
        if kind == MODEND {
            break;
        }
        reader.record(kind, wide, &mut cursor)?;
    }
    let mut module = reader.module;
    for segment in &mut module.segments {
        segment.fixups.sort_by_key(|fixup| fixup.offset);
    }
    Ok(module)
}

/// The module so far, and the names and state later records refer back to.
#[derive(Default)]
struct Reader {
    module: Module,
    names: Vec<String>,
    groups: Vec<String>,
    externs: Vec<String>,
    placed: Option<Placed>,
    /// The four target threads: the method's low two bits and the index.
    threads: [Option<(u8, usize)>; 4],
}

impl Reader {
    /// Reads one record of type `kind`, its low bit cleared into `wide`.
    fn record(&mut self, kind: u8, wide: bool, cursor: &mut Cursor<'_>) -> Result<()> {
        match kind {
            LNAMES | LLNAMES => {
                while !cursor.is_empty() {
                    self.names.push(cursor.name()?);
                }
            }
            SEGDEF => self.segment(cursor, wide)?,
            GRPDEF => {
                let group = nth(&self.names, cursor.index()?, "a group name")?.clone();
                self.groups.push(group);
            }
            EXTDEF | LEXTDEF | COMDEF | LCOMDEF | CEXTDEF => self.externals(kind, cursor)?,
            PUBDEF | LPUBDEF => self.publics(cursor, wide)?,
            LEDATA => self.data(cursor, wide, false)?,
            LIDATA => self.data(cursor, wide, true)?,
            FIXUPP => self.fixups(cursor, wide)?,
            _ => {}
        }
        Ok(())
    }

    fn segment(&mut self, cursor: &mut Cursor<'_>, wide: bool) -> Result<()> {
        let attributes = cursor.byte()?;
        if attributes >> 5 == 0 {
            // Absolute: a frame number and an offset.
            cursor.take(3)?;
        }
        cursor.number(wide)?;
        let name = nth(&self.names, cursor.index()?, "a segment name")?.clone();
        let class = nth(&self.names, cursor.index()?, "a class name")?.clone();
        self.module.segments.push(Segment {
            name,
            class,
            ..Segment::default()
        });
        Ok(())
    }

    fn externals(&mut self, kind: u8, cursor: &mut Cursor<'_>) -> Result<()> {
        while !cursor.is_empty() {
            if kind == CEXTDEF {
                let name = nth(&self.names, cursor.index()?, "an external name")?.clone();
                self.externs.push(name);
                cursor.index()?;
                continue;
            }
            self.externs.push(cursor.name()?);
            cursor.index()?;
            if kind == COMDEF || kind == LCOMDEF {
                let far = cursor.byte()? == 0x61;
                communal_length(cursor)?;
                if far {
                    communal_length(cursor)?;
                }
            }
        }
        Ok(())
    }

    fn publics(&mut self, cursor: &mut Cursor<'_>, wide: bool) -> Result<()> {
        cursor.index()?;
        let segment = cursor.index()?;
        if segment == 0 {
            // An absolute symbol: a frame number, and no segment to hold it.
            cursor.take(2)?;
        }
        while !cursor.is_empty() {
            let name = cursor.name()?;
            let offset = cursor.number(wide)?;
            cursor.index()?;
            if segment != 0 {
                nth(&self.module.segments, segment, "a segment")?;
                self.module.publics.push(Public {
                    name,
                    segment: segment - 1,
                    offset,
                });
            }
        }
        Ok(())
    }

    /// An `LEDATA` record, or an `LIDATA` one when `iterated`.
    fn data(&mut self, cursor: &mut Cursor<'_>, wide: bool, iterated: bool) -> Result<()> {
        let segment = cursor.index()?;
        let offset = cursor.number(wide)?;
        if iterated {
            let mut expanded = Vec::new();
            while !cursor.is_empty() {
                expand(cursor, wide, &mut expanded, 0)?;
            }
            place(&mut self.module, segment, offset, &expanded)?;
        } else {
            place(&mut self.module, segment, offset, cursor.data)?;
        }
        self.placed = Some(Placed {
            segment: segment - 1,
            offset,
            iterated,
        });
        Ok(())
    }

    fn fixups(&mut self, cursor: &mut Cursor<'_>, wide: bool) -> Result<()> {
        while !cursor.is_empty() {
            let subrecord = cursor.byte()?;
            if subrecord & 0x80 == 0 {
                thread(subrecord, cursor, &mut self.threads)?;
                continue;
            }
            let (offset, width, method, datum) = fixup(subrecord, cursor, wide, &self.threads)?;
            let here = self
                .placed
                .as_ref()
                .context("a fixup comes before any data record")?;
            let target = match method & 3 {
                0 => nth(&self.module.segments, datum, "a target segment")?
                    .name
                    .clone(),
                1 => nth(&self.groups, datum, "a target group")?.clone(),
                2 => nth(&self.externs, datum, "a target external")?.clone(),
                _ => bail!("a fixup targets an explicit frame number"),
            };
            if !here.iterated {
                let at = here.offset + offset;
                let segment = &mut self.module.segments[here.segment];
                ensure!(
                    at + width <= segment.data.len(),
                    "a fixup lies outside its data record"
                );
                segment.fixups.push(Fixup {
                    offset: at,
                    width,
                    target,
                });
            }
        }
        Ok(())
    }
}

/// A communal length: one byte up to 128, else a 0x81, 0x84 or 0x88 marker and 2, 3 or 4
/// bytes.
fn communal_length(cursor: &mut Cursor<'_>) -> Result<()> {
    match cursor.byte()? {
        0x81 => cursor.take(2)?,
        0x84 => cursor.take(3)?,
        0x88 => cursor.take(4)?,
        _ => &[],
    };
    Ok(())
}

/// Writes `data` at `offset` of the one-based `segment`.
fn place(module: &mut Module, segment: usize, offset: usize, data: &[u8]) -> Result<()> {
    nth(&module.segments, segment, "a segment")?;
    let end = offset
        .checked_add(data.len())
        .filter(|&end| end <= MAX_SEGMENT)
        .context("a data record lies past the supported segment size")?;
    let bytes = &mut module.segments[segment - 1].data;
    if bytes.len() < end {
        bytes.resize(end, 0);
    }
    bytes[offset..end].copy_from_slice(data);
    Ok(())
}

/// Appends one iterated data block, expanded, to `out`.
fn expand(cursor: &mut Cursor<'_>, wide: bool, out: &mut Vec<u8>, depth: usize) -> Result<()> {
    ensure!(depth < MAX_DEPTH, "iterated data blocks nest too deep");
    let repeat = cursor.number(wide)?;
    let blocks = cursor.word()?;
    let mut block = Vec::new();
    if blocks == 0 {
        let length = usize::from(cursor.byte()?);
        block.extend_from_slice(cursor.take(length)?);
    } else {
        for _ in 0..blocks {
            expand(cursor, wide, &mut block, depth + 1)?;
        }
    }
    let total = block
        .len()
        .checked_mul(repeat)
        .and_then(|added| added.checked_add(out.len()))
        .filter(|&total| total <= MAX_SEGMENT)
        .context("iterated data expands past the supported segment size")?;
    out.reserve(total - out.len());
    for _ in 0..repeat {
        out.extend_from_slice(&block);
    }
    Ok(())
}

/// Records a `THREAD` subrecord. Frame threads are read past: the frame changes no byte
/// and no name a relocation carries.
fn thread(
    subrecord: u8,
    cursor: &mut Cursor<'_>,
    threads: &mut [Option<(u8, usize)>; 4],
) -> Result<()> {
    let method = (subrecord >> 2) & 7;
    let index = if method & 3 < 3 { cursor.index()? } else { 0 };
    if subrecord & 0x40 == 0 {
        threads[usize::from(subrecord & 3)] = Some((method & 3, index));
    }
    Ok(())
}

/// Reads a `FIXUP` subrecord: the field's offset in its data record, its width, and the
/// target's method (low two bits: segment, group or external) and datum index.
fn fixup(
    first: u8,
    cursor: &mut Cursor<'_>,
    wide: bool,
    threads: &[Option<(u8, usize)>; 4],
) -> Result<(usize, usize, u8, usize)> {
    let locat = (u16::from(first) << 8) | u16::from(cursor.byte()?);
    let offset = usize::from(locat & 0x3ff);
    let width = match (locat >> 10) & 0xf {
        0 | 4 => 1,
        1 | 2 | 5 => 2,
        3 | 9 | 13 => 4,
        11 => 6,
        other => bail!("a fixup has the unknown location type {other}"),
    };
    let data = cursor.byte()?;
    if data & 0x80 == 0 && (data >> 4) & 7 < 3 {
        cursor.index()?;
    }
    let (method, datum) = if data & 0x08 == 0 {
        (data & 7, cursor.index()?)
    } else {
        let (method, datum) = threads[usize::from(data & 3)]
            .context("a fixup uses a target thread no record defined")?;
        (method | (data & 4), datum)
    };
    if data & 0x04 == 0 {
        cursor.number(wide)?;
    }
    Ok((offset, width, method, datum))
}

#[cfg(test)]
mod tests;
