//! ONBOARD-1 to ONBOARD-3: `rbit onboard` turns a binary into a project skeleton.

use std::fs;
use std::path::Path;

use object::{Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind};
use object::{SymbolScope, elf, write};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::scan::{pe_importing, put};
use super::{World, succeeds};

/// A PS2 ELF naming GCC 2.95.2 that defines `main` (8 bytes), `operator new` (4 bytes) and
/// the data symbol `table` (4 bytes).
fn ps2_elf() -> Vec<u8> {
    let mut file = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    file.flags = object::FileFlags::Elf {
        os_abi: elf::OsAbi(0),
        abi_version: 0,
        e_flags: elf::FileFlags(0x0092_0000),
    };
    let text = file.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    let data = file.add_section(Vec::new(), b".data".to_vec(), SectionKind::Data);
    for (name, section, bytes, kind) in [
        ("main", text, &[0_u8; 8][..], SymbolKind::Text),
        ("operator new", text, &[0; 4][..], SymbolKind::Text),
        ("table", data, &[0; 4][..], SymbolKind::Data),
    ] {
        let symbol = file.add_symbol(write::Symbol {
            name: name.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Undefined,
            flags: SymbolFlags::None,
        });
        file.add_symbol_data(symbol, section, bytes, 4);
    }
    let comment = file.add_section(Vec::new(), b".comment".to_vec(), SectionKind::OtherString);
    file.append_section_data(comment, b"\0GCC: (GNU) 2.95.2\0", 1);
    file.write().expect("elf")
}

/// A GC DOL with one text section.
fn dol() -> Vec<u8> {
    let mut dol = vec![0; 0x120];
    for (at, value) in [
        (0x00, 0x100_u32),
        (0x48, 0x8000_3100),
        (0x90, 0x20),
        (0xe0, 0x8000_3100),
    ] {
        put(&mut dol, at, &value.to_be_bytes());
    }
    dol
}

/// Saves `bytes` as `name` in a fresh project directory and runs `rbit onboard name --dir out`.
fn onboard(name: &str, bytes: &[u8]) -> (World, Value) {
    let world = World::new();
    fs::write(world.project().join(name), bytes).expect("binary");
    let found = succeeds(&world.rbit(&["onboard", name, "--dir", "out"])).clone();
    (world, found)
}

fn read(world: &World, relative: &str) -> String {
    fs::read_to_string(world.project().join("out").join(relative))
        .unwrap_or_else(|error| panic!("{relative}: {error}"))
}

fn exists(world: &World, relative: &str) -> bool {
    Path::new(&world.project().join("out").join(relative)).exists()
}

#[test]
fn onboard_1_a_binary_becomes_a_project_with_its_reference_and_symbols() {
    let elf = ps2_elf();

    let (world, found) = onboard("game.elf", &elf);

    assert_eq!(
        fs::read(world.project().join("out/reference/game.elf")).expect("reference"),
        elf
    );
    let project: toml::Table = read(&world, "reprobit.toml").parse().expect("project");
    assert_eq!(
        project["toolchain"]["compiler"].as_str(),
        Some("decompme/ps2/ee-gcc2.95.2-273a")
    );
    let target = &project["target"][0];
    assert_eq!(target["reference"].as_str(), Some("reference/game.elf"));
    assert_eq!(
        target["sha256"].as_str(),
        Some(hex::encode(Sha256::digest(&elf)).as_str())
    );
    assert!(
        read(&world, ".gitignore")
            .lines()
            .any(|line| line == "/.reprobit/")
    );
    let symbols = read(&world, "symbol_addrs.txt");
    assert!(
        symbols
            .lines()
            .any(|line| line == "main = 0x0; // type:func size:0x8"),
        "{symbols}"
    );
    assert!(
        symbols.lines().any(|line| line.starts_with("table = 0x0;")),
        "{symbols}"
    );
    let created: Vec<&str> = found["created"]
        .as_array()
        .expect("created")
        .iter()
        .map(|path| path.as_str().expect("path"))
        .collect();
    for file in [
        "reprobit.toml",
        "reference/game.elf",
        "symbol_addrs.txt",
        "include/ctx.h",
    ] {
        assert!(
            created.iter().any(|path| path.ends_with(file)),
            "{file} in {created:?}"
        );
    }
}

#[test]
fn onboard_1_an_existing_project_is_left_alone() {
    let world = World::new();
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");
    let before = fs::read(world.project().join("reprobit.toml")).expect("project");

    let run = world.rbit(&["onboard", "game.elf", "--dir", "."]);

    assert_ne!(run.code, 0);
    assert_eq!(
        fs::read(world.project().join("reprobit.toml")).expect("project"),
        before
    );
    assert!(!world.project().join("symbol_addrs.txt").exists());
}

#[test]
fn onboard_2_the_context_declares_each_symbol_with_a_c_name() {
    let (world, _) = onboard("game.elf", &ps2_elf());

    let context = read(&world, "include/ctx.h");

    assert!(
        context.lines().any(|line| line == "void main();"),
        "{context}"
    );
    assert!(
        context
            .lines()
            .any(|line| line == "extern unsigned char table[4];"),
        "{context}"
    );
    assert!(!context.contains("operator"), "{context}");
}

#[test]
fn onboard_3_a_ps2_elf_gets_a_splat_config() {
    let (world, found) = onboard("game.elf", &ps2_elf());

    assert_eq!(found["splitter"], "splat");
    let config = read(&world, "splat.yaml");
    for line in [
        "  platform: ps2",
        "  target_path: reference/game.elf",
        "  symbol_addrs_path: symbol_addrs.txt",
    ] {
        assert!(
            config.lines().any(|have| have == line),
            "{line} in\n{config}"
        );
    }
    assert!(config.contains("type: code"), "{config}");
    assert!(!exists(&world, "config.yml"));
}

#[test]
fn onboard_3_a_dol_gets_a_dtk_config_and_a_pe_gets_none() {
    let (world, found) = onboard("main.dol", &dol());
    assert_eq!(found["splitter"], "dtk");
    assert!(
        read(&world, "config.yml")
            .lines()
            .any(|line| line == "object: reference/main.dol")
    );
    assert!(!exists(&world, "splat.yaml"));

    let (world, found) = onboard("app.exe", &pe_importing(&["Frobnicate"]));
    assert_eq!(found.get("splitter"), None);
    assert!(!exists(&world, "splat.yaml") && !exists(&world, "config.yml"));
}
