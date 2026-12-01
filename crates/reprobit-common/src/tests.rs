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
