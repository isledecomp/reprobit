//! cpio archives in the portable `odc` format (`070707`, octal fields), which Apple's
//! packages use, and the `newc` format (`070701`, `070702`, hex fields).

use crate::{Error, slice};

/// The `st_mode` file type bits.
const TYPE: u32 = 0o170_000;

/// What a cpio entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A regular file; its data is the file's bytes.
    File,
    /// A directory.
    Dir,
    /// A symbolic link; its data is the link's target.
    Symlink,
    /// A device, FIFO or socket, which an install never needs.
    Other,
}

/// One entry of a cpio archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    /// The path as the archive spells it, such as `./usr/local/bin/r2`.
    pub path: &'a str,
    /// The `st_mode`: the type bits and the permissions.
    pub mode: u32,
    /// The file's bytes, or a symlink's target.
    pub data: &'a [u8],
}

impl Entry<'_> {
    /// What the entry is, from its mode's type bits.
    pub fn kind(&self) -> Kind {
        match self.mode & TYPE {
            0o100_000 => Kind::File,
            0o040_000 => Kind::Dir,
            0o120_000 => Kind::Symlink,
            _ => Kind::Other,
        }
    }
}

/// The entries of the cpio archive `bytes`, up to its `TRAILER!!!` entry.
///
/// # Errors
///
/// When a header has an unknown magic or a malformed field, or an entry runs past the end.
pub fn entries(bytes: &[u8]) -> Result<Vec<Entry<'_>>, Error> {
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let magic = slice(bytes, at, 6, "a cpio header")?;
        let (entry, next) = match magic {
            b"070707" => odc(bytes, at)?,
            b"070701" | b"070702" => newc(bytes, at)?,
            _ => return Err(Error::new(format!("no cpio header at byte {at}"))),
        };
        if entry.path == "TRAILER!!!" {
            return Ok(out);
        }
        out.push(entry);
        at = next;
    }
}

fn field(bytes: &[u8], at: usize, len: usize, radix: u32) -> Result<usize, Error> {
    let text = std::str::from_utf8(slice(bytes, at, len, "a cpio header")?)
        .map_err(|_| Error::new(format!("bad cpio field at byte {at}")))?;
    usize::from_str_radix(text, radix)
        .map_err(|_| Error::new(format!("bad cpio field {text:?} at byte {at}")))
}

fn name(bytes: &[u8], at: usize, size: usize) -> Result<&str, Error> {
    let raw = slice(bytes, at, size, "a cpio entry name")?;
    let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
    std::str::from_utf8(raw)
        .map_err(|_| Error::new(format!("cpio entry name at byte {at} is not UTF-8")))
}

fn mode(value: usize) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::new(format!("cpio mode {value:o} is out of range")))
}

/// An `odc` entry at `at` and the offset after it: 76 header bytes of octal fields, the
/// name with its NUL, then the data, with no padding.
fn odc(bytes: &[u8], at: usize) -> Result<(Entry<'_>, usize), Error> {
    let mode = mode(field(bytes, at + 18, 6, 8)?)?;
    let name_size = field(bytes, at + 59, 6, 8)?;
    let data_size = field(bytes, at + 65, 11, 8)?;
    let path = name(bytes, at + 76, name_size)?;
    let start = at + 76 + name_size;
    let data = slice(bytes, start, data_size, path)?;
    Ok((Entry { path, mode, data }, start + data_size))
}

/// A `newc` entry at `at` and the offset after it: 110 header bytes of hex fields, the name
/// with its NUL padded to 4 bytes, then the data padded to 4 bytes.
fn newc(bytes: &[u8], at: usize) -> Result<(Entry<'_>, usize), Error> {
    let hex = |index: usize| field(bytes, at + 6 + index * 8, 8, 16);
    let mode = mode(hex(1)?)?;
    let data_size = hex(6)?;
    let name_size = hex(11)?;
    let path = name(bytes, at + 110, name_size)?;
    let start = (at + 110 + name_size).next_multiple_of(4);
    let data = slice(bytes, start, data_size, path)?;
    Ok((
        Entry { path, mode, data },
        (start + data_size).next_multiple_of(4),
    ))
}
