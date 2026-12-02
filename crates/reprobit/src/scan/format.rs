//! The container a binary comes in: the formats `object` reads, and the console formats it
//! does not (DOL, REL, N64 ROMs, DS ROMs), each checked against its header's own constraints.

use object::{Object as _, ObjectSection as _};
use serde::Serialize;

/// The file's container and what its header says.
#[derive(Debug, Serialize)]
pub(crate) struct Format {
    /// `elf`, `irx`, `pe`, `coff`, `macho`, `dol`, `rel`, `n64` or `nds`.
    pub(crate) kind: &'static str,
    pub(crate) arch: String,
    /// `little` or `big`.
    pub(crate) endian: &'static str,
    /// The catalog platform the bytes imply, such as `ps2`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) platform: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) entry: Option<u64>,
    /// The title a ROM header holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    /// An N64 ROM's byte order: `z64`, `v64` or `n64`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) order: Option<&'static str>,
    pub(crate) segments: Vec<Segment>,
}

/// One loadable piece of the file.
#[derive(Debug, Serialize)]
pub(crate) struct Segment {
    pub(crate) name: String,
    pub(crate) offset: u64,
    /// Where it loads; none for a relocatable piece.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) address: Option<u64>,
    pub(crate) size: u64,
}

/// `e_type` of a PS2 IOP module.
const ET_SCE_IOPRELEXEC: u16 = 0xff80;
/// `e_flags` bits that name the MIPS machine.
const EF_MIPS_MACH: u32 = 0x00ff_0000;
/// `e_flags` machine bits naming the PS2's R5900 and the PSP's Allegrex.
const EF_MIPS_MACH_5900: u32 = 0x0092_0000;
const EF_MIPS_MACH_ALLEGREX: u32 = 0x00a2_0000;

/// The container `bytes` come in, if any format here reads them.
pub(crate) fn format(bytes: &[u8]) -> Option<Format> {
    object(bytes)
        .or_else(|| n64(bytes))
        .or_else(|| nds(bytes))
        .or_else(|| dol(bytes))
        .or_else(|| rel(bytes))
}

fn word(bytes: &[u8], at: usize, big: bool) -> Option<u32> {
    let quad: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(if big {
        u32::from_be_bytes(quad)
    } else {
        u32::from_le_bytes(quad)
    })
}

/// The bytes from `at` to the first NUL, trimmed; none when that is empty.
fn text(bytes: &[u8], at: usize, len: usize) -> Option<String> {
    let field = bytes.get(at..at + len)?;
    let end = field.iter().position(|&byte| byte == 0).unwrap_or(len);
    let text = String::from_utf8_lossy(&field[..end]).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// `offset..offset + size` lies within a file of `len` bytes.
fn within(len: usize, offset: u32, size: u32) -> bool {
    u64::from(offset) + u64::from(size) <= len as u64
}

/// ELF, PE, COFF and Mach-O, through `object`.
fn object(bytes: &[u8]) -> Option<Format> {
    let file = object::File::parse(bytes).ok()?;
    let arch = format!("{:?}", file.architecture()).to_lowercase();
    let e_flags = match file.flags() {
        object::FileFlags::Elf { e_flags, .. } => Some(e_flags.0),
        _ => None,
    };
    let (kind, platform) = match file.format() {
        object::BinaryFormat::Elf => {
            let big = !file.is_little_endian();
            let half: [u8; 2] = bytes.get(16..18)?.try_into().ok()?;
            let e_type = if big {
                u16::from_be_bytes(half)
            } else {
                u16::from_le_bytes(half)
            };
            let machine = e_flags.unwrap_or_default() & EF_MIPS_MACH;
            if e_type == ET_SCE_IOPRELEXEC {
                ("irx", Some("ps2"))
            } else if file.architecture() == object::Architecture::Mips {
                let platform = match machine {
                    EF_MIPS_MACH_5900 => Some("ps2"),
                    EF_MIPS_MACH_ALLEGREX => Some("psp"),
                    _ => None,
                };
                ("elf", platform)
            } else {
                ("elf", None)
            }
        }
        object::BinaryFormat::Pe => (
            "pe",
            (file.architecture() == object::Architecture::I386).then_some("win32"),
        ),
        object::BinaryFormat::Coff => ("coff", None),
        object::BinaryFormat::MachO => ("macho", Some("macosx")),
        _ => return None,
    };
    let segments = file
        .sections()
        .filter_map(|section| {
            let (offset, size) = section.file_range()?;
            Some(Segment {
                name: section.name().ok()?.to_owned(),
                offset,
                address: (section.address() != 0).then(|| section.address()),
                size,
            })
        })
        .collect();
    Some(Format {
        kind,
        arch,
        endian: if file.is_little_endian() {
            "little"
        } else {
            "big"
        },
        platform,
        entry: (file.entry() != 0).then(|| file.entry()),
        title: None,
        order: None,
        segments,
    })
}

/// An N64 ROM in any of its three byte orders, read as `z64`.
fn n64(bytes: &[u8]) -> Option<Format> {
    let order = match bytes.get(..4)? {
        [0x80, 0x37, 0x12, 0x40] => "z64",
        [0x37, 0x80, 0x40, 0x12] => "v64",
        [0x40, 0x12, 0x37, 0x80] => "n64",
        _ => return None,
    };
    let header: Vec<u8> = match order {
        "v64" => bytes
            .get(..0x40)?
            .chunks(2)
            .flat_map(|pair| [pair[1], pair[0]])
            .collect(),
        "n64" => bytes
            .get(..0x40)?
            .chunks(4)
            .flat_map(|quad| [quad[3], quad[2], quad[1], quad[0]])
            .collect(),
        _ => bytes.get(..0x40)?.to_vec(),
    };
    Some(Format {
        kind: "n64",
        arch: "mips".to_owned(),
        endian: "big",
        platform: Some("n64"),
        entry: word(&header, 0x08, true).map(u64::from),
        title: text(&header, 0x20, 20),
        order: Some(order),
        segments: Vec::new(),
    })
}

/// CRC-16/MODBUS, the DS header's own check.
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xffff, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte), |crc, _| {
            if crc & 1 == 1 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            }
        })
    })
}

/// A DS ROM whose header CRC holds: its ARM9 and ARM7 binaries and ARM9 overlays.
fn nds(bytes: &[u8]) -> Option<Format> {
    let header = bytes.get(..0x160)?;
    let stored = u16::from_le_bytes([header[0x15e], header[0x15f]]);
    if crc16(&header[..0x15e]) != stored {
        return None;
    }
    let len = bytes.len();
    let at = |offset: usize| word(header, offset, false);
    let mut segments = Vec::new();
    for (name, base) in [("arm9", 0x20), ("arm7", 0x30)] {
        let (offset, size) = (at(base)?, at(base + 12)?);
        if !within(len, offset, size) {
            return None;
        }
        segments.push(Segment {
            name: name.to_owned(),
            offset: offset.into(),
            address: Some(at(base + 8)?.into()),
            size: size.into(),
        });
    }
    let (fat, table, table_size) = (at(0x48)?, at(0x50)?, at(0x54)?);
    if within(len, table, table_size) {
        for entry in (0..table_size / 32).map(|index| usize::try_from(table + index * 32)) {
            let entry = entry.ok()?;
            let (id, ram, file) = (
                word(bytes, entry, false)?,
                word(bytes, entry + 4, false)?,
                word(bytes, entry + 24, false)?,
            );
            let slot = usize::try_from(fat.checked_add(file.checked_mul(8)?)?).ok()?;
            let (start, end) = (word(bytes, slot, false)?, word(bytes, slot + 4, false)?);
            if end < start || !within(len, start, end - start) {
                continue;
            }
            segments.push(Segment {
                name: format!("overlay{id}"),
                offset: start.into(),
                address: Some(ram.into()),
                size: (end - start).into(),
            });
        }
    }
    Some(Format {
        kind: "nds",
        arch: "arm".to_owned(),
        endian: "little",
        platform: Some("nds_arm9"),
        entry: Some(at(0x24)?.into()),
        title: text(header, 0, 12),
        order: None,
        segments,
    })
}

/// GC and Wii main memory, where a DOL loads.
const MEMORY: std::ops::Range<u32> = 0x8000_0000..0x8180_0000;

/// A GC or Wii DOL: 7 text and 11 data sections, each in the file and in main memory.
fn dol(bytes: &[u8]) -> Option<Format> {
    let header = bytes.get(..0x100)?;
    if header[0xe4..].iter().any(|&byte| byte != 0) {
        return None;
    }
    let at = |offset: usize| word(header, offset, true);
    let entry = at(0xe0)?;
    if !MEMORY.contains(&entry) {
        return None;
    }
    let mut segments = Vec::new();
    for index in 0..18 {
        let (offset, address, size) =
            (at(index * 4)?, at(0x48 + index * 4)?, at(0x90 + index * 4)?);
        if size == 0 {
            continue;
        }
        if offset < 0x100 || !within(bytes.len(), offset, size) || !MEMORY.contains(&address) {
            return None;
        }
        let name = if index < 7 {
            format!("text{index}")
        } else {
            format!("data{}", index - 7)
        };
        segments.push(Segment {
            name,
            offset: offset.into(),
            address: Some(address.into()),
            size: size.into(),
        });
    }
    (!segments.is_empty()).then(|| Format {
        kind: "dol",
        arch: "powerpc".to_owned(),
        endian: "big",
        platform: Some("gc_wii"),
        entry: Some(entry.into()),
        title: None,
        order: None,
        segments,
    })
}

/// A GC or Wii REL module: unlinked, version 1 to 3, its section table in the file.
fn rel(bytes: &[u8]) -> Option<Format> {
    let at = |offset: usize| word(bytes, offset, true);
    let (next, prev, count, table, version) = (at(4)?, at(8)?, at(0x0c)?, at(0x10)?, at(0x1c)?);
    if next != 0 || prev != 0 || !(1..=3).contains(&version) || !(1..=256).contains(&count) {
        return None;
    }
    if table < 0x40 || !within(bytes.len(), table, count * 8) {
        return None;
    }
    let mut segments = Vec::new();
    for index in 0..count {
        let entry = usize::try_from(table + index * 8).ok()?;
        let (offset, size) = (at(entry)? & !1, at(entry + 4)?);
        if offset == 0 || size == 0 {
            continue;
        }
        if !within(bytes.len(), offset, size) {
            return None;
        }
        segments.push(Segment {
            name: format!("section{index}"),
            offset: offset.into(),
            address: None,
            size: size.into(),
        });
    }
    (!segments.is_empty()).then(|| Format {
        kind: "rel",
        arch: "powerpc".to_owned(),
        endian: "big",
        platform: Some("gc_wii"),
        entry: None,
        title: None,
        order: None,
        segments,
    })
}
