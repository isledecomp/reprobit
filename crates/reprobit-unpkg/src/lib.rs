//! Reads the installer packages tools ship as: a Debian `.deb`, whose files sit in one
//! `data.tar`, and a macOS flat package (`.pkg`), a xar archive whose `Payload` files are
//! cpio archives. No maintained pure-Rust crate reads either one whole, so this does, with
//! the decompressors the workspace already links.

use std::fmt;

pub mod cpio;
pub mod deb;
pub mod pkg;

/// Why a package could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The `len` bytes of `bytes` at `at`, or an error naming `what` when they run past its end.
pub(crate) fn slice<'a>(
    bytes: &'a [u8],
    at: usize,
    len: usize,
    what: &str,
) -> Result<&'a [u8], Error> {
    at.checked_add(len)
        .and_then(|end| bytes.get(at..end))
        .ok_or_else(|| Error::new(format!("{what} runs past the end of the archive")))
}

#[cfg(test)]
mod tests;
