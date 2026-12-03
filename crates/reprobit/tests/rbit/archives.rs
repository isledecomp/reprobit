//! Tiny archives written in the test, one per format `rbit tool install` unpacks.

use std::fs;
use std::io::Write as _;
use std::path::Path;

/// A zip of `files`, stored.
pub(crate) fn zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).expect("zip"));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        zip.start_file(*name, options).expect("entry");
        zip.write_all(bytes).expect("entry bytes");
    }
    zip.finish().expect("zip");
}

/// An uncompressed tar of `files`, then of `links`: hard links as (name, target).
pub(crate) fn tar(path: &Path, files: &[(&str, &[u8])], links: &[(&str, &str)]) {
    let mut tar = tar::Builder::new(fs::File::create(path).expect("tar"));
    for (name, bytes) in files {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, name, *bytes)
            .expect("tar entry");
    }
    for (name, target) in links {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Link);
        header.set_size(0);
        tar.append_link(&mut header, name, target)
            .expect("tar link");
    }
    tar.finish().expect("tar");
}

/// A 7z of `files`, whose names the writer does not check.
pub(crate) fn sevenz(path: &Path, files: &[(&str, &[u8])]) {
    let mut writer = sevenz_rust2::ArchiveWriter::create(path).expect("7z");
    for (name, bytes) in files {
        writer
            .push_archive_entry(
                sevenz_rust2::ArchiveEntry::new_file(name),
                Some(std::io::Cursor::new(bytes.to_vec())),
            )
            .expect("7z entry");
    }
    writer.finish().expect("7z");
}

/// A RAR 5 archive of `files`, stored. No tool in the repo writes RAR, so this lays out the
/// blocks by hand: a signature, a main header, one file block per file, and an end block.
pub(crate) fn rar(path: &Path, files: &[(&str, &[u8])]) {
    let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
    // Main header: type 1, no flags, no archive flags.
    out.extend(block(&[vint(1), vint(0), vint(0)], &[]));
    for (name, bytes) in files {
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let fields = [
            vint(2),
            // Header flags: a data area follows.
            vint(2),
            vint(bytes.len() as u64),
            // File flags: the data CRC32 is present.
            vint(4),
            vint(bytes.len() as u64),
            // Attributes, then the CRC32 of the data.
            vint(0o644),
            crc.sum().to_le_bytes().to_vec(),
            // Compression info: method 0, stored. Host OS 1, Unix.
            vint(0),
            vint(1),
            vint(name.len() as u64),
            name.as_bytes().to_vec(),
        ];
        out.extend(block(&fields, bytes));
    }
    // End of archive: type 5, no flags, no end flags.
    out.extend(block(&[vint(5), vint(0), vint(0)], &[]));
    fs::write(path, out).expect("rar");
}

/// A header block: its CRC32, its size, the `fields`, and the data after it.
fn block(fields: &[Vec<u8>], data: &[u8]) -> Vec<u8> {
    let body: Vec<u8> = fields.concat();
    let mut sized = vint(body.len() as u64);
    sized.extend(body);
    let mut crc = flate2::Crc::new();
    crc.update(&sized);
    let mut out = crc.sum().to_le_bytes().to_vec();
    out.extend(sized);
    out.extend(data);
    out
}

/// RAR 5's variable-length integer: seven bits a byte, low bits first.
fn vint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}
