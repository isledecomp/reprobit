use super::le::{put_u32, u16_at, u32_at};

#[test]
fn fields_read_little_endian_within_bounds() {
    let bytes = [0x34, 0x12, 0x78, 0x56, 0xff];
    assert_eq!(u16_at(&bytes, 0), Some(0x1234));
    assert_eq!(u32_at(&bytes, 0), Some(0x5678_1234));
    assert_eq!(u16_at(&bytes, 3), Some(0xff56));
}

#[test]
fn a_field_past_the_end_is_none() {
    let bytes = [0_u8; 4];
    assert_eq!(u16_at(&bytes, 3), None);
    assert_eq!(u32_at(&bytes, 1), None);
    assert_eq!(u32_at(&bytes, usize::MAX - 1), None);
}

#[test]
fn a_write_past_the_end_changes_nothing() {
    let mut bytes = [0_u8; 6];
    assert_eq!(put_u32(&mut bytes, 2, 0x0403_0201), Some(()));
    assert_eq!(bytes, [0, 0, 1, 2, 3, 4]);
    assert_eq!(put_u32(&mut bytes, 3, 0xffff_ffff), None);
    assert_eq!(put_u32(&mut bytes, usize::MAX, 1), None);
    assert_eq!(bytes, [0, 0, 1, 2, 3, 4]);
}

#[test]
fn widened_reads_match_the_narrow_ones_and_stop_at_the_end() {
    let bytes = [0x34, 0x12, 0x78, 0x56, 0xff];
    assert_eq!(super::le::u16_usize(&bytes, 0), Some(0x1234));
    assert_eq!(super::le::u32_usize(&bytes, 0), Some(0x5678_1234));
    assert_eq!(super::le::u16_usize(&bytes, 4), None);
    assert_eq!(super::le::u32_usize(&bytes, 2), None);
}

#[test]
fn signed_reinterprets_the_bits() {
    assert_eq!(super::le::signed(0xffff_fffe), -2);
    assert_eq!(super::le::signed(7), 7);
}

#[test]
fn section_headers_follow_the_optional_header() {
    let mut bytes = [0_u8; 20];
    bytes[16] = 4;
    assert_eq!(super::coff::section_header(&bytes, 0), Some(24));
    assert_eq!(super::coff::section_header(&bytes, 2), Some(104));
    assert_eq!(super::coff::section_header(&bytes, usize::MAX), None);
    assert_eq!(super::coff::section_header(&bytes[..16], 0), None);
}

/// A symbol entry and one auxiliary record of `kind`, `class`, and `size`.
fn function_symbol(kind: u16, class: u8, aux: u8, size: u32) -> [u8; 36] {
    let mut bytes = [0_u8; 36];
    bytes[14..16].copy_from_slice(&kind.to_le_bytes());
    bytes[16] = class;
    bytes[17] = aux;
    bytes[22..26].copy_from_slice(&size.to_le_bytes());
    bytes
}

#[test]
fn an_external_function_takes_its_size_from_its_auxiliary_record() {
    assert_eq!(
        super::coff::function_size(&function_symbol(0x20, 2, 1, 12), 0),
        Some(12)
    );
}

#[test]
fn symbols_without_a_recorded_size_have_none() {
    use super::coff::function_size;
    // Static, not a function, no auxiliary record, zero size, truncated.
    assert_eq!(function_size(&function_symbol(0x20, 3, 1, 12), 0), None);
    assert_eq!(function_size(&function_symbol(0x00, 2, 1, 12), 0), None);
    assert_eq!(function_size(&function_symbol(0x20, 2, 0, 12), 0), None);
    assert_eq!(function_size(&function_symbol(0x20, 2, 1, 0), 0), None);
    assert_eq!(
        function_size(&function_symbol(0x20, 2, 1, 12)[..24], 0),
        None
    );
}

#[test]
fn a_function_ends_at_its_size_then_the_next_symbol_then_its_section() {
    use super::coff::function_end;
    assert_eq!(function_end(4, Some(6), [8, 30], 40), 10);
    assert_eq!(function_end(4, None, [2, 4, 30, 8], 40), 8);
    assert_eq!(function_end(4, None, [2, 4], 40), 40);
}

#[test]
fn line_number_symbols_mark_places_inside_a_function() {
    use super::coff::marks_inside_function;
    for name in [".bf", ".lf", ".ef", ".bb", ".eb"] {
        assert!(marks_inside_function(name), "{name}");
    }
    for name in ["_main", ".text", ".bss", ""] {
        assert!(!marks_inside_function(name), "{name}");
    }
}
