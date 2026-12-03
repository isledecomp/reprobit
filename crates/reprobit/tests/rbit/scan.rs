//! `rbit scan`: crypto constants, tagged imports, and strings, read from bytes alone.

use std::fs;

use serde_json::{Value, json};

use super::{World, succeeds};

mod draft;
mod format;
mod names;

/// Runs `rbit scan <file> <extra>` on `bytes`.
pub(crate) fn scan(bytes: &[u8], extra: &[&str]) -> Value {
    let world = World::new();
    fs::write(world.project().join("target.bin"), bytes).expect("target");
    let mut args = vec!["scan", "target.bin"];
    args.extend(extra);
    succeeds(&world.rbit(&args)).clone()
}

const AES_SBOX: [u8; 16] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
];

pub(crate) fn put(file: &mut [u8], at: usize, bytes: &[u8]) {
    file[at..at + bytes.len()].copy_from_slice(bytes);
}

/// SCAN-1: tables and initial values are found in either byte order.
#[test]
fn scan_1_crypto_constants_are_found_with_their_byte_order() {
    let mut file = vec![0x11; 300];
    put(&mut file, 7, &AES_SBOX);
    let crc: Vec<u8> = [0_u32, 0x7707_3096, 0xee0e_612c, 0x9909_51ba]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    put(&mut file, 100, &crc);
    let sha: Vec<u8> = [0x6a09_e667_u32, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a]
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect();
    put(&mut file, 200, &sha);

    let found = scan(&file, &[]);

    assert_eq!(
        found["crypto"],
        json!([
            { "name": "aes-sbox", "offset": 7, "endian": "bytes" },
            { "name": "crc32-table", "offset": 100, "endian": "little" },
            { "name": "sha256-init", "offset": 200, "endian": "big" },
        ])
    );
    assert_eq!(scan(&[0x11; 300], &[])["crypto"], json!([]));
}

/// A 32-bit PE whose `.idata` imports `names` from `KERNEL32.dll`.
pub(crate) fn pe_importing(names: &[&str]) -> Vec<u8> {
    let mut file = vec![0; 0x400];
    let u16_at = |file: &mut Vec<u8>, at: usize, value: u16| put(file, at, &value.to_le_bytes());
    let u32_at = |file: &mut Vec<u8>, at: usize, value: u32| put(file, at, &value.to_le_bytes());
    put(&mut file, 0, b"MZ");
    u32_at(&mut file, 0x3c, 0x40);
    put(&mut file, 0x40, b"PE\0\0");
    u16_at(&mut file, 0x44, 0x14c);
    u16_at(&mut file, 0x46, 1);
    u16_at(&mut file, 0x54, 0xe0);
    u16_at(&mut file, 0x56, 0x0102);
    let optional = 0x58;
    u16_at(&mut file, optional, 0x10b);
    u32_at(&mut file, optional + 28, 0x40_0000);
    u32_at(&mut file, optional + 32, 0x1000);
    u32_at(&mut file, optional + 36, 0x200);
    u32_at(&mut file, optional + 56, 0x2000);
    u32_at(&mut file, optional + 60, 0x200);
    u32_at(&mut file, optional + 92, 16);
    // Data directory 1, the import table.
    u32_at(&mut file, optional + 96 + 8, 0x1000);
    u32_at(&mut file, optional + 96 + 12, 40);
    let section = optional + 0xe0;
    put(&mut file, section, b".idata\0\0");
    u32_at(&mut file, section + 8, 0x200);
    u32_at(&mut file, section + 12, 0x1000);
    u32_at(&mut file, section + 16, 0x200);
    u32_at(&mut file, section + 20, 0x200);
    u32_at(&mut file, section + 36, 0xc000_0040);
    // File offset of an RVA in `.idata`.
    let at = |rva: u32| (rva - 0x1000 + 0x200) as usize;
    let (lookup, address, dll) = (0x1040_u32, 0x1060_u32, 0x1080_u32);
    u32_at(&mut file, at(0x1000), lookup);
    u32_at(&mut file, at(0x100c), dll);
    u32_at(&mut file, at(0x1010), address);
    put(&mut file, at(dll), b"KERNEL32.dll\0");
    let mut hint = 0x10a0_u32;
    for (index, name) in names.iter().enumerate() {
        let slot = u32::try_from(index * 4).expect("slot");
        u32_at(&mut file, at(lookup + slot), hint);
        u32_at(&mut file, at(address + slot), hint);
        put(&mut file, at(hint) + 2, name.as_bytes());
        hint += u32::try_from(name.len() + 4).expect("name") & !1;
    }
    file
}

/// SCAN-2: each import carries its library and the purposes its name shows.
#[test]
fn scan_2_imports_are_tagged_by_purpose() {
    let file = pe_importing(&["CreateFileA", "RegOpenKeyExA", "VirtualAlloc", "Frobnicate"]);

    let found = scan(&file, &[]);

    let tags = |name: &str| {
        let import = found["imports"]
            .as_array()
            .expect("imports")
            .iter()
            .find(|import| import["name"] == name)
            .unwrap_or_else(|| panic!("{name} missing: {}", found["imports"]));
        assert_eq!(import["library"], "KERNEL32.dll", "{import}");
        import["tags"].clone()
    };
    assert_eq!(tags("CreateFileA"), json!(["file"]));
    assert_eq!(tags("RegOpenKeyExA"), json!(["registry"]));
    assert_eq!(tags("VirtualAlloc"), json!(["memory"]));
    assert_eq!(tags("Frobnicate"), json!([]));
    assert_eq!(scan(b"not an executable", &[])["imports"], json!([]));
}

fn strings(found: &Value) -> Vec<(u64, String, String)> {
    found["strings"]
        .as_array()
        .expect("strings")
        .iter()
        .map(|item| {
            (
                item["offset"].as_u64().expect("offset"),
                item["encoding"].as_str().expect("encoding").to_owned(),
                item["text"].as_str().expect("text").to_owned(),
            )
        })
        .collect()
}

/// SCAN-3: printable runs in ASCII and UTF-16LE, at least `--min` characters long.
#[test]
fn scan_3_strings_carry_their_offset_and_encoding() {
    let mut file = vec![1];
    file.extend(b"hello\x02abc\x03");
    let wide = file.len();
    file.extend("World".encode_utf16().flat_map(u16::to_le_bytes));
    file.push(4);

    let found = strings(&scan(&file, &[]));
    let short = strings(&scan(&file, &["--min", "3"]));

    let text = |items: &[(u64, String, String)]| -> Vec<String> {
        items.iter().map(|item| item.2.clone()).collect()
    };
    assert_eq!(
        found,
        vec![
            (1, "ascii".to_owned(), "hello".to_owned()),
            (wide as u64, "utf-16le".to_owned(), "World".to_owned()),
        ]
    );
    assert_eq!(text(&short), ["hello", "abc", "World"]);
}

/// SCAN-4: `--limit` caps the listed strings, and `strings_total` counts them all.
#[test]
fn scan_4_the_limit_keeps_the_first_strings_and_counts_all() {
    let found = scan(b"\x01first\x01second\x01third\x01", &["--limit", "2"]);

    let listed: Vec<String> = strings(&found).into_iter().map(|item| item.2).collect();
    assert_eq!(listed, ["first", "second"]);
    assert_eq!(found["strings_total"], 3);
}

/// SCAN-5: an ELF's DWARF, `.mdebug` and `.comment` lines are listed by kind.
#[test]
fn scan_5_an_elf_lists_its_debug_sections() {
    use object::{Architecture, BinaryFormat, Endianness, SectionKind, write};
    let mut elf = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    let info = elf.add_section(Vec::new(), b".debug_info".to_vec(), SectionKind::Debug);
    // unit_length 7, version 2, abbrev offset 0, address size 4.
    elf.append_section_data(info, &[7, 0, 0, 0, 2, 0, 0, 0, 0, 0, 4], 1);
    let mdebug = elf.add_section(Vec::new(), b".mdebug".to_vec(), SectionKind::Debug);
    elf.append_section_data(mdebug, &[0x09, 0x79, 0, 0], 4);
    let comment = elf.add_section(Vec::new(), b".comment".to_vec(), SectionKind::OtherString);
    elf.append_section_data(comment, b"\0GCC: (GNU) 2.95.2\0GCC: (GNU) 2.95.2\0", 1);

    let found = scan(&elf.write().expect("elf"), &[]);

    assert_eq!(
        found["debug"],
        json!([
            {"kind": "dwarf", "section": ".debug_info", "version": 2},
            {"kind": "mdebug", "section": ".mdebug"},
            {"kind": "comment", "section": ".comment", "text": "GCC: (GNU) 2.95.2"},
        ])
    );
}

/// SCAN-5: a PE's `CodeView` record gives the PDB path the linker wrote.
#[test]
fn scan_5_a_pe_names_its_pdb() {
    let mut file = pe_importing(&["CreateFileA"]);
    let optional = 0x58;
    let (entry, record) = (0x1100_u32, 0x1120_u32);
    let at = |rva: u32| (rva - 0x1000 + 0x200) as usize;
    let path = b"C:\\game\\Release\\game.pdb\0";
    let size = u32::try_from(24 + path.len()).expect("size");
    // Data directory 6, the debug directory: one 28-byte entry.
    put(&mut file, optional + 96 + 6 * 8, &entry.to_le_bytes());
    put(&mut file, optional + 96 + 6 * 8 + 4, &28_u32.to_le_bytes());
    put(&mut file, at(entry) + 12, &2_u32.to_le_bytes());
    put(&mut file, at(entry) + 16, &size.to_le_bytes());
    put(&mut file, at(entry) + 20, &record.to_le_bytes());
    let raw = u32::try_from(at(record)).expect("offset");
    put(&mut file, at(entry) + 24, &raw.to_le_bytes());
    put(&mut file, at(record), b"RSDS");
    put(&mut file, at(record) + 4, &[0xab; 16]);
    put(&mut file, at(record) + 20, &1_u32.to_le_bytes());
    put(&mut file, at(record) + 24, path);

    let found = scan(&file, &[]);

    assert_eq!(
        found["debug"],
        json!([{"kind": "pdb", "text": "C:\\game\\Release\\game.pdb"}])
    );
}

/// SCAN-6: source file names come from every string, past `--limit`.
#[test]
fn scan_6_source_file_names_are_listed_once() {
    let mut file = vec![0; 8];
    for text in [
        "Assertion failed: p, file src\\player.c, line 9",
        "game/world.cpp",
        "readme.txt",
        "game/world.cpp",
    ] {
        file.extend(text.as_bytes());
        file.push(0);
    }

    let found = scan(&file, &["--limit", "0"]);

    assert_eq!(found["sources"], json!(["src\\player.c", "game/world.cpp"]));
    assert_eq!(found["strings"], json!([]));
}
