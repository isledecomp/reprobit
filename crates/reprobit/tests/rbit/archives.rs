//! Tiny archives written in the test, one per format `rbit tool install` unpacks.

use std::fmt::Write as _;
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

/// One cpio entry: a file with its mode, or a symlink to a target.
pub(crate) enum CpioEntry<'a> {
    File(&'a str, u32, &'a [u8]),
    Symlink(&'a str, &'a str),
}

/// A cpio archive in the portable "odc" format Apple's packages use.
pub(crate) fn cpio_odc(entries: &[CpioEntry<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut push = |name: &str, mode: u32, data: &[u8]| {
        let header = format!(
            "070707{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:06o}{:011o}{:06o}{:011o}",
            0,
            out.len() % 0o777_777,
            mode,
            0,
            0,
            1,
            0,
            0,
            name.len() + 1,
            data.len(),
        );
        out.extend(header.as_bytes());
        out.extend(name.as_bytes());
        out.push(0);
        out.extend(data);
    };
    for entry in entries {
        match entry {
            CpioEntry::File(name, mode, data) => push(name, 0o100_000 | mode, data),
            CpioEntry::Symlink(name, target) => push(name, 0o120_755, target.as_bytes()),
        }
    }
    push("TRAILER!!!", 0, &[]);
    out
}

/// `data` gzip compressed.
pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(data).expect("gzip");
    encoder.finish().expect("gzip")
}

/// `data` xz compressed.
pub(crate) fn xz(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    lzma_rs::xz_compress(&mut &data[..], &mut out).expect("xz");
    out
}

/// `data` in Apple's pbzx framing: a magic and flags, then chunks of an
/// uncompressed size and a length, each an xz stream.
pub(crate) fn pbzx(data: &[u8]) -> Vec<u8> {
    let chunk = 1 << 16;
    let mut out = b"pbzx".to_vec();
    out.extend((chunk as u64).to_be_bytes());
    for (index, part) in data.chunks(chunk).enumerate() {
        let packed = xz(part);
        let last = (index + 1) * chunk >= data.len();
        let flags: u64 = if last { 0 } else { 1 << 24 };
        out.extend(flags.to_be_bytes());
        out.extend((packed.len() as u64).to_be_bytes());
        out.extend(packed);
    }
    out
}

/// A xar archive (a macOS flat package) holding each `(path, bytes)` as a stored file,
/// with the directories its paths name.
pub(crate) fn xar(path: &Path, files: &[(&str, &[u8])]) {
    // The heap opens with the TOC's 20-byte SHA-1 checksum, which readers may skip.
    let mut heap = vec![0_u8; 20];
    let mut toc = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xar><toc>\
         <checksum style=\"sha1\"><offset>0</offset><size>20</size></checksum>",
    );
    let mut id = 0;
    let mut open: Vec<&str> = Vec::new();
    for (name, bytes) in files {
        let parts: Vec<&str> = name.split('/').collect();
        let (dirs, leaf) = parts.split_at(parts.len() - 1);
        while !dirs.starts_with(&open) {
            open.pop();
            toc.push_str("</file>");
        }
        for dir in &dirs[open.len()..] {
            id += 1;
            write!(
                toc,
                "<file id=\"{id}\"><name>{dir}</name><type>directory</type>"
            )
            .expect("toc");
            open.push(dir);
        }
        id += 1;
        write!(
            toc,
            "<file id=\"{id}\"><name>{}</name><type>file</type><data>\
             <length>{len}</length><offset>{offset}</offset><size>{len}</size>\
             <encoding style=\"application/octet-stream\"/></data></file>",
            leaf[0],
            len = bytes.len(),
            offset = heap.len(),
        )
        .expect("toc");
        heap.extend(*bytes);
    }
    for _ in open {
        toc.push_str("</file>");
    }
    toc.push_str("</toc></xar>");
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(toc.as_bytes()).expect("toc");
    let packed = encoder.finish().expect("toc");
    let mut out = b"xar!".to_vec();
    out.extend(28_u16.to_be_bytes());
    out.extend(1_u16.to_be_bytes());
    out.extend((packed.len() as u64).to_be_bytes());
    out.extend((toc.len() as u64).to_be_bytes());
    out.extend(1_u32.to_be_bytes());
    out.extend(packed);
    out.extend(heap);
    fs::write(path, out).expect("xar");
}

/// A Debian package: an `ar` archive of `debian-binary` and each `(name, bytes)` member.
pub(crate) fn deb(path: &Path, members: &[(&str, &[u8])]) {
    let mut out = b"!<arch>\n".to_vec();
    let all = std::iter::once(("debian-binary", &b"2.0\n"[..])).chain(members.iter().copied());
    for (name, bytes) in all {
        out.extend(
            format!(
                "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
                name,
                0,
                0,
                0,
                "100644",
                bytes.len()
            )
            .as_bytes(),
        );
        out.extend(bytes);
        if bytes.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    fs::write(path, out).expect("deb");
}

/// A tar of `files`, then of `symlinks` as (name, target), in memory.
pub(crate) fn tar_bytes(files: &[(&str, &[u8])], symlinks: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, bytes) in files {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        tar.append_data(&mut header, name, *bytes)
            .expect("tar entry");
    }
    for (name, target) in symlinks {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, name, target)
            .expect("tar symlink");
    }
    tar.into_inner().expect("tar")
}
