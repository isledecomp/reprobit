//! The layout of a PE image's headers: offsets from the start of the `PE\0\0`
//! signature, which the file header follows, so a COFF field sits at its COFF
//! offset plus [`FILE_HEADER`].

use crate::coff;

/// The file offset of the 32-bit pointer to the PE signature.
pub const SIGNATURE_POINTER: usize = 0x3c;
/// The bytes that open the PE headers.
pub const SIGNATURE: &[u8; 4] = b"PE\0\0";

/// The offset of the file header, which follows the signature.
pub const FILE_HEADER: usize = SIGNATURE.len();
/// File header: the section count, a 16-bit value.
pub const SECTION_COUNT: usize = FILE_HEADER + coff::SECTION_COUNT;
/// File header: the link time stamp.
pub const TIMESTAMP: usize = FILE_HEADER + 4;
/// File header: the optional header's size, a 16-bit value.
pub const OPTIONAL_SIZE: usize = FILE_HEADER + coff::OPTIONAL_SIZE;

/// The offset of the optional header, which follows the file header.
pub const OPTIONAL_HEADER: usize = FILE_HEADER + coff::FILE_HEADER;
/// Optional header: the checksum, a 32-bit value.
pub const CHECKSUM: usize = OPTIONAL_HEADER + 64;
/// Optional header: the magic of a PE32+ image, a 16-bit value at its start.
pub const MAGIC_PE32_PLUS: u16 = 0x20b;
/// Optional header: where the data directories start in a PE32 image.
pub const DIRECTORIES_PE32: usize = 96;
/// Optional header: where the data directories start in a PE32+ image.
pub const DIRECTORIES_PE32_PLUS: usize = 112;
/// Bytes in a data directory entry: a 32-bit RVA, then a 32-bit size.
pub const DIRECTORY: usize = 8;

/// Section header: the size in memory.
pub const SECTION_VIRTUAL_SIZE: usize = 8;
/// Section header: the RVA the section loads at.
pub const SECTION_RVA: usize = 12;
/// Section header: the size of the raw data.
pub const SECTION_RAW_SIZE: usize = coff::SECTION_SIZE;
/// Section header: the file offset of the raw data.
pub const SECTION_RAW_DATA: usize = coff::SECTION_DATA;
