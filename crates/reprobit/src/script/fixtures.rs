//! Small `object::write` fixtures for the script tests, never game binaries.

use object::write::{Object, Relocation, Symbol, SymbolSection};
use object::{
    Architecture, BinaryFormat, Endianness, RelocationFlags, SectionKind, SymbolFlags, SymbolKind,
    SymbolScope,
};

/// `IMAGE_REL_I386_DIR32` and `IMAGE_REL_I386_REL32`.
pub(crate) const DIR32: u16 = 0x06;
pub(crate) const REL32: u16 = 0x14;

/// A one-function object: `code` in `.text`, as symbol `name` of its whole size,
/// with relocations `(offset, target, type)` against undefined symbols.
pub(crate) fn object(
    format: BinaryFormat,
    architecture: Architecture,
    endianness: Endianness,
    name: &str,
    code: &[u8],
    relocations: &[(u64, &str, u16)],
) -> Vec<u8> {
    let mut object = Object::new(format, architecture, endianness);
    // The names already carry any `_` an i386 compiler adds.
    object.mangling = object::write::Mangling::None;
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    object.append_section_data(text, code, 4);
    object.add_symbol(Symbol {
        name: name.as_bytes().to_vec(),
        value: 0,
        size: code.len() as u64,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    for &(offset, target, typ) in relocations {
        let symbol = object.add_symbol(Symbol {
            name: target.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind: SymbolKind::Unknown,
            scope: SymbolScope::Unknown,
            weak: false,
            section: SymbolSection::Undefined,
            flags: SymbolFlags::None,
        });
        object
            .add_relocation(
                text,
                Relocation {
                    offset,
                    symbol,
                    addend: 0,
                    flags: RelocationFlags::Coff {
                        typ: object::pe::RelocationType(typ),
                    },
                },
            )
            .expect("the relocation is added");
    }
    object.write().expect("the object is written")
}

/// An ELF object holding the function `name`, with one relocation of ELF type `typ` at
/// `offset` against the undefined symbol `target` and the addend `addend`.
pub(crate) fn elf_relocated(
    architecture: Architecture,
    endianness: Endianness,
    name: &str,
    code: &[u8],
    (offset, target, typ, addend): (u64, &str, u32, i64),
) -> Vec<u8> {
    let mut object = Object::new(BinaryFormat::Elf, architecture, endianness);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    object.append_section_data(text, code, 4);
    object.add_symbol(Symbol {
        name: name.as_bytes().to_vec(),
        value: 0,
        size: code.len() as u64,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    let symbol = object.add_symbol(Symbol {
        name: target.as_bytes().to_vec(),
        value: 0,
        size: 0,
        kind: SymbolKind::Unknown,
        scope: SymbolScope::Unknown,
        weak: false,
        section: SymbolSection::Undefined,
        flags: SymbolFlags::None,
    });
    object
        .add_relocation(
            text,
            Relocation {
                offset,
                symbol,
                addend,
                flags: RelocationFlags::Elf {
                    r_type: object::elf::RelocationType(typ),
                },
            },
        )
        .expect("the relocation is added");
    object.write().expect("the object is written")
}

/// `R_MIPS_32`.
pub(crate) const MIPS_32: u32 = 2;

/// A big-endian MIPS ELF object holding the function `name`, and the file-local data symbol
/// `label` of `data` in `.data`, with a word relocation against the undefined symbol
/// `target` at `offset` within the data.
pub(crate) fn elf_with_data(
    name: &str,
    code: &[u8],
    label: &str,
    data: &[u8],
    (offset, target): (u64, &str),
) -> Vec<u8> {
    let mut object = Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Big);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    object.append_section_data(text, code, 4);
    object.add_symbol(Symbol {
        name: name.as_bytes().to_vec(),
        value: 0,
        size: code.len() as u64,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    let section = object.add_section(Vec::new(), b".data".to_vec(), SectionKind::Data);
    // Bytes before `label`, so its extent is its own size and offset, not the section's.
    let start = object.append_section_data(section, &[0xee; 4], 4);
    object.add_symbol(Symbol {
        name: b"before".to_vec(),
        value: start,
        size: 4,
        kind: SymbolKind::Data,
        scope: SymbolScope::Compilation,
        weak: false,
        section: SymbolSection::Section(section),
        flags: SymbolFlags::None,
    });
    let value = object.append_section_data(section, data, 4);
    object.add_symbol(Symbol {
        name: label.as_bytes().to_vec(),
        value,
        size: data.len() as u64,
        kind: SymbolKind::Data,
        scope: SymbolScope::Compilation,
        weak: false,
        section: SymbolSection::Section(section),
        flags: SymbolFlags::None,
    });
    let symbol = object.add_symbol(Symbol {
        name: target.as_bytes().to_vec(),
        value: 0,
        size: 0,
        kind: SymbolKind::Unknown,
        scope: SymbolScope::Unknown,
        weak: false,
        section: SymbolSection::Undefined,
        flags: SymbolFlags::None,
    });
    object
        .add_relocation(
            section,
            Relocation {
                offset: value + offset,
                symbol,
                addend: 0,
                flags: RelocationFlags::Elf {
                    r_type: object::elf::RelocationType(MIPS_32),
                },
            },
        )
        .expect("the relocation is added");
    object.write().expect("the object is written")
}

/// An i386 COFF object holding the function `name`.
pub(crate) fn coff(name: &str, code: &[u8], relocations: &[(u64, &str, u16)]) -> Vec<u8> {
    object(
        BinaryFormat::Coff,
        Architecture::I386,
        Endianness::Little,
        name,
        code,
        relocations,
    )
}
