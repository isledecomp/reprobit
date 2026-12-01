//! Build-time metadata normalization for PE, ELF, and Mach-O images.

use anyhow::{Context, Result, bail, ensure};
use object::Object;
use reprobit_common::{coff, le, pe};

/// The normalizations a target may name.
pub(crate) const NORMALIZATIONS: &[&str] = &["pe-timestamps", "pe-checksum", "build-id"];

/// The fields a target may stamp.
pub(crate) const STAMPS: &[&str] = &["pe-timestamp", "pe-checksum"];

/// Writes each declared field value into `bytes`.
pub(crate) fn stamp(
    bytes: &mut [u8],
    fields: &std::collections::BTreeMap<String, u32>,
) -> Result<()> {
    for (name, value) in fields {
        let (head, _) = pe_sections(bytes).with_context(|| format!("{name} needs a PE image"))?;
        let at = match name.as_str() {
            "pe-timestamp" => head + pe::TIMESTAMP,
            "pe-checksum" => head + pe::CHECKSUM,
            other => bail!("unknown stamp {other}; known: {}", STAMPS.join(", ")),
        };
        bytes
            .get_mut(at..at + 4)
            .context("the PE header is truncated")?
            .copy_from_slice(&value.to_le_bytes());
    }
    Ok(())
}

/// Applies the named normalizations to `bytes` and returns how many fields changed.
pub(crate) fn normalize(bytes: &mut [u8], names: &[String]) -> Result<usize> {
    let mut changed = 0;
    for name in names {
        changed += match name.as_str() {
            "pe-timestamps" => pe_timestamps(bytes)?,
            "pe-checksum" => {
                let (head, _) = pe_sections(bytes).context("pe-checksum needs a PE image")?;
                zero(bytes, &[(head + pe::CHECKSUM, 4)])
            }
            "build-id" => {
                let fields = build_id(bytes);
                ensure!(
                    !fields.is_empty(),
                    "build-id found no PE debug signature, ELF build-id, or Mach-O UUID"
                );
                zero(bytes, &fields)
            }
            other => bail!(
                "unknown normalization {other}; known: {}",
                NORMALIZATIONS.join(", ")
            ),
        };
    }
    Ok(changed)
}

/// A PE section as `(name, rva, virtual size, file offset, file size)`.
type Section = (String, usize, usize, usize, usize);

/// A PE image's header offset and sections.
pub(super) fn pe_sections(bytes: &[u8]) -> Option<(usize, Vec<Section>)> {
    let head = le::u32_usize(bytes, pe::SIGNATURE_POINTER)?;
    if bytes.get(head..head + pe::SIGNATURE.len())? != pe::SIGNATURE {
        return None;
    }
    let count = le::u16_usize(bytes, head + pe::SECTION_COUNT)?;
    let optional = le::u16_usize(bytes, head + pe::OPTIONAL_SIZE)?;
    let table = head + pe::OPTIONAL_HEADER + optional;
    let sections = (0..count)
        .filter_map(|index| {
            let at = table + index * coff::SECTION_HEADER;
            let name = String::from_utf8_lossy(bytes.get(at..at + 8)?)
                .trim_end_matches('\0')
                .to_owned();
            Some((
                name,
                le::u32_usize(bytes, at + pe::SECTION_RVA)?,
                le::u32_usize(bytes, at + pe::SECTION_VIRTUAL_SIZE)?,
                le::u32_usize(bytes, at + pe::SECTION_RAW_DATA)?,
                le::u32_usize(bytes, at + pe::SECTION_RAW_SIZE)?,
            ))
        })
        .collect();
    Some((head, sections))
}

/// The file offset and size of PE data directory `index`, when present.
fn pe_directory(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let (head, sections) = pe_sections(bytes)?;
    let optional = head + pe::OPTIONAL_HEADER;
    let directories = match le::u16_at(bytes, optional) {
        Some(pe::MAGIC_PE32_PLUS) => optional + pe::DIRECTORIES_PE32_PLUS,
        _ => optional + pe::DIRECTORIES_PE32,
    };
    let entry = directories + index * pe::DIRECTORY;
    let rva = le::u32_usize(bytes, entry)?;
    let size = le::u32_usize(bytes, entry + 4)?;
    let offset = sections
        .iter()
        .find(|(_, start, virtual_size, _, raw)| {
            rva != 0 && rva >= *start && rva < start + (*virtual_size).max(*raw)
        })
        .map(|(_, start, _, offset, _)| rva - start + offset)?;
    Some((offset, size))
}

/// Zeroes the fields where a linker or resource compiler records when it ran:
/// the file header, export directory, debug directory entries, and resource
/// directory tables. Code and data are untouched.
fn pe_timestamps(bytes: &mut [u8]) -> Result<usize> {
    let (head, _) = pe_sections(bytes).context("pe-timestamps needs a PE image")?;
    let mut fields = vec![(head + pe::TIMESTAMP, 4)];
    if let Some((at, _)) = pe_directory(bytes, 0).filter(|(_, size)| *size != 0) {
        fields.push((at + 4, 4));
    }
    if let Some((at, size)) = pe_directory(bytes, 6) {
        fields.extend((0..size / 28).map(|entry| (at + entry * 28 + 4, 4)));
    }
    if let Some((base, _)) = pe_directory(bytes, 2) {
        let mut pending = vec![base];
        while let Some(table) = pending.pop() {
            fields.push((table + 4, 4));
            let entries = le::u16_usize(bytes, table + 12).unwrap_or(0)
                + le::u16_usize(bytes, table + 14).unwrap_or(0);
            for entry in 0..entries {
                let target = le::u32_usize(bytes, table + 16 + entry * 8 + 4).unwrap_or(0);
                if target & 0x8000_0000 != 0 && pending.len() < 4096 {
                    pending.push(base + (target & 0x7fff_ffff));
                }
            }
        }
    }
    Ok(zero(bytes, &fields))
}

/// Zeroes each `(offset, length)` field and returns how many were not zero.
fn zero(bytes: &mut [u8], fields: &[(usize, usize)]) -> usize {
    let mut changed = 0;
    for (at, length) in fields {
        if let Some(field) = bytes.get_mut(*at..at + length)
            && field.iter().any(|byte| *byte != 0)
        {
            field.fill(0);
            changed += 1;
        }
    }
    changed
}

/// The fields that identify one link rather than its content: the PE
/// `CodeView` signature (`RSDS` GUID and age, or `NB10` signature and age),
/// the ELF GNU build-id, and each Mach-O `LC_UUID` with the code signature
/// that hashes it, universal binaries included. Linkers fill them with
/// random or time-based values.
fn build_id(bytes: &[u8]) -> Vec<(usize, usize)> {
    if pe_sections(bytes).is_some() {
        let Some((table, size)) = pe_directory(bytes, 6) else {
            return Vec::new();
        };
        return (0..size / 28)
            .filter_map(|entry| {
                let at = table + entry * 28;
                (le::u32_usize(bytes, at + 12)? == 2).then_some(())?;
                let data = le::u32_usize(bytes, at + 24)?;
                match bytes.get(data..data + 4)? {
                    b"RSDS" => Some((data + 4, 20)),
                    b"NB10" => Some((data + 8, 8)),
                    _ => None,
                }
            })
            .collect();
    }
    if let Some(fields) = mach_uuids(bytes, 0) {
        return fields;
    }
    // The build-id is a slice of `bytes`, so its address gives its offset.
    object::File::parse(bytes)
        .ok()
        .and_then(|file| file.build_id().ok().flatten())
        .map_or_default(|id| vec![(id.as_ptr().addr() - bytes.as_ptr().addr(), id.len())])
}

/// Each `LC_UUID` payload and code signature in a thin or universal Mach-O
/// at `base`, of either byte order, since `PowerPC` images are big-endian.
fn mach_uuids(bytes: &[u8], base: usize) -> Option<Vec<(usize, usize)>> {
    let word = |at: usize, big: bool| {
        let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        usize::try_from(if big {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        })
        .ok()
    };
    match word(base, true)? {
        0xcafe_babe => {
            let mut fields = Vec::new();
            for arch in 0..word(base + 4, true)?.min(64) {
                fields.extend(mach_uuids(bytes, word(base + 8 + arch * 20 + 8, true)?)?);
            }
            Some(fields)
        }
        magic @ (0xfeed_face | 0xfeed_facf | 0xcefa_edfe | 0xcffa_edfe) => {
            let big = matches!(magic, 0xfeed_face | 0xfeed_facf);
            let wide = matches!(magic, 0xfeed_facf | 0xcffa_edfe);
            let mut at = base + if wide { 32 } else { 28 };
            let mut fields = Vec::new();
            for _ in 0..word(base + 16, big)? {
                match word(at, big)? {
                    0x1b => fields.push((at + 8, 16)),
                    // The code signature hashes the pages that hold the UUID.
                    0x1d => fields.push((base + word(at + 8, big)?, word(at + 12, big)?)),
                    _ => {}
                }
                at += word(at + 4, big)?.max(8);
            }
            Some(fields)
        }
        _ => None,
    }
}
