//! Debian packages: an `ar` archive whose `data.tar` member holds the files.

use std::io::Read as _;

use crate::{Error, slice};

/// The bytes a `.deb` starts with: the `ar` magic, then its first member's name.
pub const MAGIC: &[u8] = b"!<arch>\ndebian-binary";

/// The decompressed `data.tar` of the Debian package `bytes`.
///
/// # Errors
///
/// When `bytes` is not an `ar` archive, holds no `data.tar` member, or that member is
/// compressed with a method other than gzip, xz or zstd, or does not decompress.
pub fn data_tar(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut at = b"!<arch>\n".len();
    if !bytes.starts_with(&MAGIC[..at]) {
        return Err(Error::new("not an ar archive"));
    }
    while at < bytes.len() {
        let header = slice(bytes, at, 60, "an ar member header")?;
        if &header[58..60] != b"`\n" {
            return Err(Error::new(format!("bad ar member header at byte {at}")));
        }
        let name = String::from_utf8_lossy(&header[..16]);
        let name = name.trim_end().trim_end_matches('/');
        let size: usize = String::from_utf8_lossy(&header[48..58])
            .trim()
            .parse()
            .map_err(|_| Error::new(format!("bad size for ar member {name}")))?;
        let data = slice(bytes, at + 60, size, name)?;
        if let Some(method) = name.strip_prefix("data.tar") {
            return decompress(data, method, name);
        }
        // Members start on even offsets.
        at += 60 + size + size % 2;
    }
    Err(Error::new("the package holds no data.tar"))
}

fn decompress(data: &[u8], method: &str, name: &str) -> Result<Vec<u8>, Error> {
    let failed =
        |error: &dyn std::fmt::Display| Error::new(format!("cannot decompress {name}: {error}"));
    let mut out = Vec::new();
    match method {
        "" => out.extend_from_slice(data),
        ".gz" => {
            flate2::read::MultiGzDecoder::new(data)
                .read_to_end(&mut out)
                .map_err(|error| failed(&error))?;
        }
        ".xz" => {
            lzma_rs::xz_decompress(&mut &data[..], &mut out).map_err(|error| failed(&error))?;
        }
        ".zst" => {
            ruzstd::decoding::StreamingDecoder::new(data)
                .map_err(|error| failed(&error))?
                .read_to_end(&mut out)
                .map_err(|error| failed(&error))?;
        }
        _ => {
            return Err(Error::new(format!(
                "{name} uses a compression rbit does not read"
            )));
        }
    }
    Ok(out)
}
