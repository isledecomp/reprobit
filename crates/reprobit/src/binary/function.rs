//! Pulling one function out of an object file.

use anyhow::{Context, Result, ensure};
use object::{Object, ObjectSection, ObjectSymbol};
use reprobit_common::coff;

use super::omf;

/// A function's bytes and relocations, comparable across two object files.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Function {
    pub(crate) bytes: Vec<u8>,
    /// `(offset within the function, target symbol name)`.
    pub(crate) relocations: Vec<(u64, String)>,
    /// Each field the linker patches, in the order of `relocations`.
    pub(crate) relocated: Vec<Field>,
    /// ARM code in Thumb state.
    pub(crate) thumb: bool,
}

/// Where `symbol`'s code starts, and whether it is Thumb code: an ARM function symbol
/// marks Thumb code by setting bit 0 of its value, one above its first byte.
pub(crate) fn code_address(
    file: &object::File<'_>,
    symbol: &object::Symbol<'_, '_>,
) -> (u64, bool) {
    let address = symbol.address();
    let thumb = file.architecture() == object::Architecture::Arm
        && symbol.kind() == object::SymbolKind::Text
        && address & 1 == 1;
    (address & !u64::from(thumb), thumb)
}

/// The bits of a function the linker patches: from `offset` within the function, the
/// bits set in each byte of `clear`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) offset: usize,
    pub(crate) clear: Vec<u8>,
}

impl Field {
    /// A field of `width` whole bytes.
    fn whole(offset: usize, width: usize) -> Self {
        Self {
            offset,
            clear: vec![0xff; width],
        }
    }
}

/// The bits of the 4-byte word a MIPS ELF relocation of type `kind` patches: the
/// 26-bit jump target, or the 16-bit immediate, with the opcode and registers left
/// to compare. `None` for a type that patches the whole word.
fn mips_patched(kind: object::elf::RelocationType) -> Option<u32> {
    use object::elf;
    match kind {
        elf::R_MIPS_26 => Some(0x03ff_ffff),
        elf::R_MIPS_HI16
        | elf::R_MIPS_LO16
        | elf::R_MIPS_GPREL16
        | elf::R_MIPS_LITERAL
        | elf::R_MIPS_GOT16
        | elf::R_MIPS_PC16
        | elf::R_MIPS_CALL16
        | elf::R_MIPS_GOT_DISP
        | elf::R_MIPS_GOT_PAGE
        | elf::R_MIPS_GOT_OFST
        | elf::R_MIPS_GOT_HI16
        | elf::R_MIPS_GOT_LO16
        | elf::R_MIPS_CALL_HI16
        | elf::R_MIPS_CALL_LO16 => Some(0x0000_ffff),
        _ => None,
    }
}

/// The defined function symbols of a COFF, ELF, or Mach-O object, in
/// symbol-table order, each name once.
pub(crate) fn functions(object_bytes: &[u8]) -> Result<Vec<String>> {
    if omf::is_omf(object_bytes) {
        return Ok(omf_functions(&omf::parse(object_bytes)?));
    }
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
    if omf::is_omf(object_bytes) {
        return omf_function(&omf::parse(object_bytes)?, symbol).map(|(_, _, function)| function);
    }
    locate(object_bytes, symbol).map(|(_, function)| function)
}

/// The symbol `name` of `file`, its section, and its offset in that section.
pub(crate) fn defined<'data, 'file>(
    file: &'file object::File<'data>,
    name: &str,
) -> Result<(
    object::Symbol<'data, 'file>,
    object::Section<'data, 'file>,
    u64,
)> {
    let found = file
        .symbols()
        .find(|item| item.name() == Ok(name))
        .with_context(|| format!("the object has no symbol {name}"))?;
    let index = found
        .section_index()
        .context("the symbol is not defined in a section")?;
    let section = file.section_by_index(index)?;
    let start = code_address(file, &found).0 - section.address();
    Ok((found, section, start))
}

/// The index of the section that holds `symbol`, and the symbol's offset in it.
pub(crate) fn placement(object_bytes: &[u8], symbol: &str) -> Result<(usize, u64)> {
    if omf::is_omf(object_bytes) {
        let (segment, start, _) = omf_function(&omf::parse(object_bytes)?, symbol)?;
        return Ok((segment, u64::try_from(start)?));
    }
    let file = object::File::parse(object_bytes)?;
    let (_, section, start) = defined(&file, symbol)?;
    Ok((section.index().0, start))
}

/// A code section of an object: its index and name, size and alignment in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) align: u64,
}

/// The code sections of an object in section order, for working out where a linker puts
/// them; empty for an OMF object, whose segments carry no alignment here.
pub(crate) fn spans(object_bytes: &[u8]) -> Vec<Span> {
    if omf::is_omf(object_bytes) {
        return Vec::new();
    }
    let Ok(file) = object::File::parse(object_bytes) else {
        return Vec::new();
    };
    file.sections()
        .filter(|section| section.kind() == object::SectionKind::Text)
        .map(|section| Span {
            index: section.index().0,
            name: section.name().unwrap_or_default().to_owned(),
            size: section.size(),
            align: section.align().max(1),
        })
        .collect()
}

/// Like [`function`], with the file offset of the function's first byte.
///
/// # Errors
///
/// Fails for an OMF object, whose segments are not runs of file bytes, as for a missing symbol.
pub(crate) fn locate(object_bytes: &[u8], symbol: &str) -> Result<(usize, Function)> {
    ensure!(
        !omf::is_omf(object_bytes),
        "an OMF object's code is not one run of file bytes"
    );
    let file = object::File::parse(object_bytes)?;
    let (found, section, start) = defined(&file, symbol)?;
    let index = section.index();
    let others = file
        .symbols()
        .filter(|item| {
            item.section_index() == Some(index)
                && !item.name().is_ok_and(coff::marks_inside_function)
        })
        .filter_map(|item| usize::try_from(code_address(&file, &item).0 - section.address()).ok());
    let end = u64::try_from(coff::function_end(
        usize::try_from(start)?,
        usize::try_from(found.size()).ok().filter(|&size| size > 0),
        others,
        usize::try_from(section.size())?,
    ))?;
    let data = section.data()?;
    let bytes = data
        .get(usize::try_from(start)?..usize::try_from(end)?)
        .context("the symbol lies outside its section")?
        .to_vec();
    let mips = matches!(
        file.architecture(),
        object::Architecture::Mips | object::Architecture::Mips64
    );
    let mut relocations: Vec<(u64, String, usize, Option<u32>)> = section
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
            let patched = match relocation.flags() {
                object::RelocationFlags::Elf { r_type } if mips && width == 4 => {
                    mips_patched(r_type)
                }
                _ => None,
            };
            (offset - start, target.unwrap_or_default(), width, patched)
        })
        .collect();
    relocations.sort();
    let relocated = relocations
        .iter()
        .map(|(offset, _, width, patched)| {
            let offset = usize::try_from(*offset)?;
            Ok(match patched {
                // The relocation patches some bits of one instruction word.
                Some(bits) => Field {
                    offset,
                    clear: match file.endianness() {
                        object::Endianness::Little => bits.to_le_bytes(),
                        object::Endianness::Big => bits.to_be_bytes(),
                    }
                    .to_vec(),
                },
                None => Field::whole(offset, *width),
            })
        })
        .collect::<Result<_>>()?;
    let relocations = relocations
        .into_iter()
        .map(|(offset, target, ..)| (offset, target))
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
            thumb: code_address(&file, &found).1,
        },
    ))
}

/// The public names of an OMF object's code segments, in file order, each once.
fn omf_functions(module: &omf::Module) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for public in &module.publics {
        let code = module.segments[public.segment].is_code();
        if code && !public.name.is_empty() && !names.contains(&public.name) {
            names.push(public.name.clone());
        }
    }
    names
}

/// `symbol` of an OMF object: its segment index, its offset there, and its bytes with the
/// fixups inside them as relocations. Like an ELF symbol without a size, it ends at the next
/// public name of its segment, or the end of the segment's bytes.
fn omf_function(module: &omf::Module, symbol: &str) -> Result<(usize, usize, Function)> {
    let public = module
        .publics
        .iter()
        .find(|public| public.name == symbol)
        .with_context(|| format!("the object has no symbol {symbol}"))?;
    let segment = &module.segments[public.segment];
    let start = public.offset;
    let others = module
        .publics
        .iter()
        .filter(|other| other.segment == public.segment)
        .map(|other| other.offset);
    let end = coff::function_end(start, None, others, segment.data.len());
    let bytes = segment
        .data
        .get(start..end)
        .context("the symbol lies outside its segment")?
        .to_vec();
    let inside: Vec<&omf::Fixup> = segment
        .fixups
        .iter()
        .filter(|fixup| fixup.offset >= start && fixup.offset + fixup.width <= end)
        .collect();
    let mut relocations = Vec::with_capacity(inside.len());
    let mut relocated = Vec::with_capacity(inside.len());
    for fixup in inside {
        let offset = fixup.offset - start;
        relocations.push((u64::try_from(offset)?, fixup.target.clone()));
        relocated.push(Field::whole(offset, fixup.width));
    }
    Ok((
        public.segment,
        start,
        Function {
            bytes,
            relocations,
            relocated,
            thumb: false,
        },
    ))
}
