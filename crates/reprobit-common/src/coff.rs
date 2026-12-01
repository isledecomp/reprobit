//! The layout of an i386 COFF object: the sizes of its records and the
//! offsets of the fields the rewrites read and move.

use crate::le;

/// `IMAGE_FILE_MACHINE_I386`.
pub const MACHINE_I386: u16 = 0x14c;
/// Bytes in the file header.
pub const FILE_HEADER: usize = 20;
/// Bytes in a section header.
pub const SECTION_HEADER: usize = 40;
/// Bytes in a symbol table entry; an auxiliary record is the same size.
pub const SYMBOL: usize = 18;
/// Bytes in a relocation.
pub const RELOCATION: usize = 10;
/// Bytes in a line-number record.
pub const LINE_NUMBER: usize = 6;

/// File header: the machine type, a 16-bit value.
pub const MACHINE: usize = 0;
/// File header: the section count, a 16-bit value.
pub const SECTION_COUNT: usize = 2;
/// File header: the file offset of the symbol table.
pub const SYMBOL_TABLE: usize = 8;
/// File header: the symbol count.
pub const SYMBOL_COUNT: usize = 12;
/// File header: the optional header's size, a 16-bit value.
pub const OPTIONAL_SIZE: usize = 16;

/// Section header: the size of the raw data.
pub const SECTION_SIZE: usize = 16;
/// Section header: the file offset of the raw data.
pub const SECTION_DATA: usize = 20;
/// Section header: the file offset of the relocations.
pub const SECTION_RELOCATIONS: usize = 24;
/// Section header: the file offset of the line numbers.
pub const SECTION_LINES: usize = 28;
/// Section header: the relocation count, a 16-bit value.
pub const SECTION_RELOCATION_COUNT: usize = 32;
/// Section header: the line-number count, a 16-bit value.
pub const SECTION_LINE_COUNT: usize = 34;
/// Section header: the characteristics flags.
pub const SECTION_FLAGS: usize = 36;
/// Characteristics flag: more relocations than the 16-bit count holds.
pub const RELOCATIONS_OVERFLOW: usize = 0x0100_0000;

/// Relocation: the offset of the field within the section.
pub const RELOCATION_OFFSET: usize = 0;
/// Relocation: the index of the symbol it names.
pub const RELOCATION_SYMBOL: usize = 4;
/// Relocation: the type, a 16-bit value.
pub const RELOCATION_KIND: usize = 8;

/// Symbol: the value, an offset within its section.
pub const SYMBOL_VALUE: usize = 8;
/// Symbol: the one-based section number, a signed 16-bit value.
pub const SYMBOL_SECTION: usize = 12;
/// Symbol: the type, a 16-bit value.
pub const SYMBOL_KIND: usize = 14;
/// Symbol: the storage class, a byte.
pub const SYMBOL_CLASS: usize = 16;
/// Symbol: the count of auxiliary records after it, a byte.
pub const SYMBOL_AUX: usize = 17;

/// The file offset of section header `index`, or `None` where the file
/// header is truncated or the offset overflows.
#[must_use]
pub fn section_header(bytes: &[u8], index: usize) -> Option<usize> {
    FILE_HEADER
        .checked_add(le::u16_usize(bytes, OPTIONAL_SIZE)?)?
        .checked_add(SECTION_HEADER.checked_mul(index)?)
}

/// Whether `name` is a line-number symbol: `.bf`, `.lf`, and `.ef`
/// (storage class 101) and `.bb` and `.eb` (class 100) mark places inside
/// a function, so none of them ends one.
#[must_use]
pub fn marks_inside_function(name: &str) -> bool {
    matches!(name, ".bf" | ".lf" | ".ef" | ".bb" | ".eb")
}

/// Symbol type: the derived-type bits, and their value for a function.
const DERIVED_TYPE: u16 = 0x30;
const DERIVED_FUNCTION: u16 = 0x20;
/// Storage class of an external symbol.
const CLASS_EXTERNAL: u8 = 2;
/// Auxiliary function record: the function's size in bytes.
pub const AUX_FUNCTION_SIZE: usize = 4;

/// The size the auxiliary function record gives the symbol entry at `at`,
/// read as the `object` crate reads it: an external function with at least
/// one auxiliary record. `None` where the symbol records no size.
#[must_use]
pub fn function_size(bytes: &[u8], at: usize) -> Option<usize> {
    let kind = le::u16_at(bytes, at.checked_add(SYMBOL_KIND)?)?;
    let class = *bytes.get(at.checked_add(SYMBOL_CLASS)?)?;
    let aux = *bytes.get(at.checked_add(SYMBOL_AUX)?)?;
    (aux > 0 && kind & DERIVED_TYPE == DERIVED_FUNCTION && class == CLASS_EXTERNAL).then_some(())?;
    le::u32_usize(bytes, at.checked_add(SYMBOL + AUX_FUNCTION_SIZE)?).filter(|&size| size > 0)
}

/// Where a function that starts at section offset `start` ends: after
/// `size` bytes where its symbol records a size, else at the nearest of
/// `others` past `start`, else at `section_size`. `others` are the section
/// offsets of the other symbols in its section, less those
/// [`marks_inside_function`] names. `rbit` and the MSVC 4.x rewrites both
/// cut a function here, so they compare and rewrite the same bytes.
#[must_use]
pub fn function_end(
    start: usize,
    size: Option<usize>,
    others: impl IntoIterator<Item = usize>,
    section_size: usize,
) -> usize {
    match size {
        Some(size) => start.saturating_add(size),
        None => others
            .into_iter()
            .filter(|&offset| offset > start)
            .min()
            .unwrap_or(section_size),
    }
}
