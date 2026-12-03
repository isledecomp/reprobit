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
