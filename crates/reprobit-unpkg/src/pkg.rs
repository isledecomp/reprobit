//! macOS flat packages: a xar archive whose `Payload` files, one per component package,
//! are cpio archives, gzip or pbzx compressed.

use std::io::Read as _;

use crate::{Error, slice};

/// The bytes a xar archive starts with.
pub const MAGIC: &[u8] = b"xar!";

/// Longest table of contents read, decompressed; a real one is a few hundred kilobytes.
const TOC_LIMIT: u64 = 64 << 20;

/// The decompressed cpio archive of each `Payload` in the flat package `bytes`, in the
/// order of the table of contents.
///
/// # Errors
///
/// When `bytes` is not a xar archive, its table of contents does not parse, it holds no
/// `Payload`, or a payload uses a compression this does not read.
pub fn payloads(bytes: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    let header = slice(bytes, 0, 28, "the xar header")?;
    if !header.starts_with(MAGIC) {
        return Err(Error::new("not a xar archive"));
    }
    let header_size = usize::from(u16::from_be_bytes([header[4], header[5]]));
    let packed = be64(&header[8..16]);
    let unpacked = be64(&header[16..24]);
    if unpacked > TOC_LIMIT {
        return Err(Error::new(format!(
            "the xar table of contents claims {unpacked} bytes"
        )));
    }
    let packed = usize::try_from(packed)
        .map_err(|_| Error::new("the xar table of contents is too large"))?;
    let mut toc = String::new();
    flate2::read::ZlibDecoder::new(slice(
        bytes,
        header_size,
        packed,
        "the xar table of contents",
    )?)
    .take(TOC_LIMIT)
    .read_to_string(&mut toc)
    .map_err(|error| Error::new(format!("cannot read the xar table of contents: {error}")))?;
    let heap = bytes.get(header_size + packed..).unwrap_or_default();
    let document = roxmltree::Document::parse(&toc).map_err(|error| {
        Error::new(format!("the xar table of contents does not parse: {error}"))
    })?;
    let mut out = Vec::new();
    for file in document
        .descendants()
        .filter(|node| node.has_tag_name("file"))
    {
        if child_text(file, "name") != Some("Payload") || child_text(file, "type") != Some("file") {
            continue;
        }
        let path = path_of(file);
        let stored = heap_data(file, heap, &path)?;
        out.push(cpio_of(&stored, &path)?);
    }
    if out.is_empty() {
        return Err(Error::new("the package holds no Payload"));
    }
    Ok(out)
}

fn be64(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn child<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    tag: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(tag))
}

fn child_text<'a>(node: roxmltree::Node<'a, '_>, tag: &str) -> Option<&'a str> {
    child(node, tag)
        .and_then(|child| child.text())
        .map(str::trim)
}

/// The `/`-joined names of `file` and the `<file>` elements around it.
fn path_of(file: roxmltree::Node<'_, '_>) -> String {
    let mut names: Vec<&str> = file
        .ancestors()
        .filter(|node| node.has_tag_name("file"))
        .filter_map(|node| child_text(node, "name"))
        .collect();
    names.reverse();
    names.join("/")
}

/// The bytes `file` stores in the heap, undoing the xar-level encoding.
fn heap_data(file: roxmltree::Node<'_, '_>, heap: &[u8], path: &str) -> Result<Vec<u8>, Error> {
    let data = child(file, "data").ok_or_else(|| Error::new(format!("{path} has no data")))?;
    let number = |tag: &str| {
        child_text(data, tag)
            .and_then(|text| text.parse::<usize>().ok())
            .ok_or_else(|| Error::new(format!("{path} has no {tag}")))
    };
    let stored = slice(heap, number("offset")?, number("length")?, path)?;
    let style = child(data, "encoding")
        .and_then(|node| node.attribute("style"))
        .unwrap_or("application/octet-stream");
    match style {
        "application/octet-stream" => Ok(stored.to_vec()),
        // xar's "gzip" encoding is a zlib stream.
        "application/x-gzip" => {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(stored)
                .read_to_end(&mut out)
                .map_err(|error| Error::new(format!("cannot decompress {path}: {error}")))?;
            Ok(out)
        }
        _ => Err(Error::new(format!(
            "{path} uses the xar encoding {style}, which rbit does not read"
        ))),
    }
}

/// The cpio archive inside the payload `bytes`: gzip, pbzx, or already plain.
fn cpio_of(bytes: &[u8], path: &str) -> Result<Vec<u8>, Error> {
    let failed =
        |error: &dyn std::fmt::Display| Error::new(format!("cannot decompress {path}: {error}"));
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes)
            .read_to_end(&mut out)
            .map_err(|error| failed(&error))?;
        Ok(out)
    } else if bytes.starts_with(b"pbzx") {
        pbzx(bytes, path)
    } else if bytes.starts_with(b"0707") {
        Ok(bytes.to_vec())
    } else {
        Err(Error::new(format!(
            "{path} is neither gzip, pbzx, nor cpio"
        )))
    }
}

/// Apple's pbzx framing: `pbzx` and a block size, then chunks of flags and a length; each
/// chunk is an xz stream, or stored when it does not start with xz's magic. A chunk whose
/// flags lack bit 24 is the last.
fn pbzx(bytes: &[u8], path: &str) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut at = 12;
    loop {
        let flags = be64(slice(bytes, at, 8, path)?);
        let length = usize::try_from(be64(slice(bytes, at + 8, 8, path)?))
            .map_err(|_| Error::new(format!("a {path} chunk is too large")))?;
        let chunk = slice(bytes, at + 16, length, path)?;
        if chunk.starts_with(b"\xfd7zXZ\0") {
            lzma_rs::xz_decompress(&mut &chunk[..], &mut out)
                .map_err(|error| Error::new(format!("cannot decompress {path}: {error}")))?;
        } else {
            out.extend_from_slice(chunk);
        }
        at += 16 + length;
        if flags & 1 << 24 == 0 || at >= bytes.len() {
            return Ok(out);
        }
    }
}
