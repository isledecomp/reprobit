//! SCAN-7: `rbit scan` names the container, its architecture, platform, entry and segments,
//! from small hand-built files of each format.

use object::{Architecture, BinaryFormat, Endianness, SectionKind, elf, write};
use serde_json::{Value, json};

use super::scan::{pe_importing, put, scan};

fn be32(file: &mut [u8], at: usize, value: u32) {
    put(file, at, &value.to_be_bytes());
}

fn le32(file: &mut [u8], at: usize, value: u32) {
    put(file, at, &value.to_le_bytes());
}

/// The `format` the scan gives `bytes`.
fn format(bytes: &[u8]) -> Value {
    scan(bytes, &["--limit", "0"])["format"].clone()
}

/// A little-endian MIPS ELF whose flags name the R5900.
fn r5900_elf() -> Vec<u8> {
    let mut file = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    file.flags = object::FileFlags::Elf {
        os_abi: elf::OsAbi(0),
        abi_version: 0,
        e_flags: elf::FileFlags(0x0092_0000),
    };
    let text = file.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    file.append_section_data(text, &[0; 8], 4);
    file.write().expect("elf")
}

#[test]
fn scan_7_an_r5900_elf_is_ps2_and_type_0xff80_is_an_irx() {
    let mut bytes = r5900_elf();

    let found = format(&bytes);
    assert_eq!(found["kind"], "elf");
    assert_eq!(found["arch"], "mips");
    assert_eq!(found["endian"], "little");
    assert_eq!(found["platform"], "ps2");

    put(&mut bytes, 16, &0xff80_u16.to_le_bytes());
    let found = format(&bytes);
    assert_eq!(found["kind"], "irx");
    assert_eq!(found["platform"], "ps2");
}

#[test]
fn scan_7_a_dol_lists_its_text_section_and_entry() {
    let mut dol = vec![0; 0x120];
    be32(&mut dol, 0x00, 0x100);
    be32(&mut dol, 0x48, 0x8000_3100);
    be32(&mut dol, 0x90, 0x20);
    be32(&mut dol, 0xe0, 0x8000_3100);

    let found = format(&dol);

    assert_eq!(found["kind"], "dol");
    assert_eq!(found["arch"], "powerpc");
    assert_eq!(found["endian"], "big");
    assert_eq!(found["platform"], "gc_wii");
    assert_eq!(found["entry"], 0x8000_3100_u32);
    assert_eq!(
        found["segments"],
        json!([{"name": "text0", "offset": 0x100, "address": 0x8000_3100_u32, "size": 0x20}])
    );
}

#[test]
fn scan_7_a_rel_lists_the_sections_that_have_bytes() {
    let mut rel = vec![0; 0x60];
    be32(&mut rel, 0x00, 7);
    be32(&mut rel, 0x0c, 2);
    be32(&mut rel, 0x10, 0x40);
    be32(&mut rel, 0x1c, 1);
    // Section 0 is empty; section 1 is executable code at 0x50.
    be32(&mut rel, 0x48, 0x50 | 1);
    be32(&mut rel, 0x4c, 0x10);

    let found = format(&rel);

    assert_eq!(found["kind"], "rel");
    assert_eq!(found["platform"], "gc_wii");
    assert_eq!(
        found["segments"],
        json!([{"name": "section1", "offset": 0x50, "size": 0x10}])
    );
}

#[test]
fn scan_7_an_n64_rom_reads_the_same_in_z64_and_v64_order() {
    let mut z64 = vec![0; 0x1000];
    put(&mut z64, 0, &[0x80, 0x37, 0x12, 0x40]);
    be32(&mut z64, 0x08, 0x8000_0400);
    put(&mut z64, 0x20, b"TESTGAME            ");
    let v64: Vec<u8> = z64.chunks(2).flat_map(|pair| [pair[1], pair[0]]).collect();

    for (rom, order) in [(&z64, "z64"), (&v64, "v64")] {
        let found = format(rom);
        assert_eq!(found["kind"], "n64", "{order}");
        assert_eq!(found["arch"], "mips", "{order}");
        assert_eq!(found["platform"], "n64", "{order}");
        assert_eq!(found["entry"], 0x8000_0400_u32, "{order}");
        assert_eq!(found["title"], "TESTGAME", "{order}");
        assert_eq!(found["order"], order);
    }
}

/// CRC-16/MODBUS, which the DS header uses for its own CRC.
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xffff_u16;
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

#[test]
fn scan_7_a_ds_rom_lists_arm9_arm7_and_its_overlays() {
    let mut rom = vec![0; 0x280];
    put(&mut rom, 0, b"TESTGAME");
    // ARM9 at 0x200, ARM7 at 0x220, each 0x20 bytes.
    for (at, (offset, entry, ram)) in [
        (0x20, (0x200, 0x0200_0800, 0x0200_0000)),
        (0x30, (0x220, 0x0238_0000, 0x0238_0000)),
    ] {
        le32(&mut rom, at, offset);
        le32(&mut rom, at + 4, entry);
        le32(&mut rom, at + 8, ram);
        le32(&mut rom, at + 12, 0x20);
    }
    // FAT at 0x240, one file 0x260..0x270; the ARM9 overlay table at 0x248, one entry.
    le32(&mut rom, 0x48, 0x240);
    le32(&mut rom, 0x4c, 8);
    le32(&mut rom, 0x50, 0x248);
    le32(&mut rom, 0x54, 32);
    le32(&mut rom, 0x240, 0x260);
    le32(&mut rom, 0x244, 0x270);
    le32(&mut rom, 0x248 + 4, 0x0210_0000);
    le32(&mut rom, 0x248 + 8, 0x10);
    put(&mut rom, 0x15c, &0xcf56_u16.to_le_bytes());
    let crc = crc16(&rom[..0x15e]);
    put(&mut rom, 0x15e, &crc.to_le_bytes());

    let found = format(&rom);

    assert_eq!(found["kind"], "nds");
    assert_eq!(found["arch"], "arm");
    assert_eq!(found["platform"], "nds_arm9");
    assert_eq!(found["entry"], 0x0200_0800);
    assert_eq!(found["title"], "TESTGAME");
    assert_eq!(
        found["segments"],
        json!([
            {"name": "arm9", "offset": 0x200, "address": 0x0200_0000, "size": 0x20},
            {"name": "arm7", "offset": 0x220, "address": 0x0238_0000, "size": 0x20},
            {"name": "overlay0", "offset": 0x260, "address": 0x0210_0000, "size": 0x10},
        ])
    );

    // A header whose CRC is wrong is no DS ROM.
    rom[0] ^= 1;
    assert_eq!(format(&rom), Value::Null);
}

#[test]
fn scan_7_pe_coff_and_macho_name_their_platform_where_the_bytes_show_one() {
    let object = |format, architecture| {
        let mut file = write::Object::new(format, architecture, Endianness::Little);
        let text = file.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
        file.append_section_data(text, &[0xc3], 1);
        file.write().expect("object")
    };

    let pe = format(&pe_importing(&["Frobnicate"]));
    assert_eq!(
        (pe["kind"].clone(), pe["platform"].clone()),
        (json!("pe"), json!("win32"))
    );
    assert_eq!(pe["arch"], "i386");

    let coff = format(&object(BinaryFormat::Coff, Architecture::I386));
    assert_eq!(coff["kind"], "coff");
    assert_eq!(coff.get("platform"), None);

    let macho = format(&object(BinaryFormat::MachO, Architecture::X86_64));
    assert_eq!(
        (macho["kind"].clone(), macho["platform"].clone()),
        (json!("macho"), json!("macosx"))
    );
}

#[test]
fn scan_7_a_file_in_no_known_format_has_no_format() {
    assert_eq!(format(&[0; 0x400]), Value::Null);
}
