//! Little-endian fields of object files and images. Every read and write is
//! bounds-checked, so a truncated or hostile file yields `None` rather than a
//! panic, and an offset near `usize::MAX` cannot wrap.

/// The `N` bytes at `at`, or `None` past the end.
fn field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// The 16-bit value at `at`, or `None` past the end.
pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    field(bytes, at).map(u16::from_le_bytes)
}

/// The 32-bit value at `at`, or `None` past the end.
pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    field(bytes, at).map(u32::from_le_bytes)
}

/// The 16-bit value at `at` widened to `usize`, or `None` past the end.
pub fn u16_usize(bytes: &[u8], at: usize) -> Option<usize> {
    u16_at(bytes, at).map(usize::from)
}

/// The 32-bit value at `at` as a `usize`, or `None` past the end or where it
/// does not fit.
pub fn u32_usize(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32_at(bytes, at)?).ok()
}

/// The bits of `value` read as a signed 32-bit integer.
#[must_use]
pub fn signed(value: u32) -> i32 {
    i32::from_le_bytes(value.to_le_bytes())
}

/// Writes `value` at `at`, or returns `None` past the end and writes nothing.
pub fn put_u32(bytes: &mut [u8], at: usize, value: u32) -> Option<()> {
    bytes
        .get_mut(at..at.checked_add(4)?)?
        .copy_from_slice(&value.to_le_bytes());
    Some(())
}
