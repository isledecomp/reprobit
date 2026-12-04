//! ONBOARD-1 to ONBOARD-3: `rbit onboard` turns a binary into a project skeleton.

use std::fmt::Write as _;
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
fn onboard_1_binary_becomes_project_with_reference_and_symbols() {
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
fn onboard_1_existing_project_is_left_alone() {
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
/// ONBOARD-2.
fn onboard_2_context_declares_each_symbol_with_c_name() {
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
fn onboard_3_ps2_elf_gets_splat_config() {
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
fn onboard_3_dol_gets_dtk_config_and_pe_gets_none() {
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

/// A catalog `splat` that writes its arguments to `split.args` in its working directory,
/// then runs `tail`, a script fragment for the host shell.
fn fake_splat(world: &World, tail: &str) {
    let (file, script) = if cfg!(windows) {
        (
            "splat.cmd",
            format!("@echo off\r\necho %*> split.args\r\n{tail}\r\n"),
        )
    } else {
        (
            "splat",
            format!("#!/bin/sh\necho \"$@\" > split.args\n{tail}\n"),
        )
    };
    let mirror = world.temp.path().join("mirror").join(file);
    fs::write(&mirror, &script).expect("script");
    let catalog = world.temp.path().join("catalog.toml");
    let mut text = fs::read_to_string(&catalog).expect("catalog");
    write!(
        text,
        "\n[tools.splat]\nkind = \"tool\"\nsummary = \"Records its arguments\"\nversion = \"1\"\nbin = {{ splat = \"{file}\" }}\n\
         [[tools.splat.get]]\nurl = {url:?}\nsha256 = \"{pin}\"\nas = \"{file}\"\n",
        url = mirror.display().to_string(),
        pin = hex::encode(Sha256::digest(script.as_bytes())),
    )
    .expect("write to a string");
    fs::write(&catalog, text).expect("catalog");
}

/// Runs `rbit onboard game.elf --dir out --split <extra>` with `splat` ending on `tail`.
fn split(tail: &str, extra: &[&str]) -> (World, super::Run) {
    let world = World::new();
    fake_splat(&world, tail);
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");
    let mut args = vec!["onboard", "game.elf", "--dir", "out", "--split"];
    args.extend(extra);
    let run = world.rbit(&args);
    (world, run)
}

#[test]
/// ONBOARD-4.
fn onboard_4_split_runs_catalog_splitter_in_project() {
    let (world, run) = split("exit 0", &[]);

    let found = succeeds(&run);
    assert_eq!(found["split"]["tool"], "splat");
    assert_eq!(found["split"]["status"], 0);
    assert_eq!(found["split"]["timed_out"], false);
    assert_eq!(read(&world, "split.args").trim(), "split splat.yaml");
}

#[test]
/// ONBOARD-4.
fn onboard_4_failed_split_fails_and_keeps_skeleton() {
    let (world, run) = split(if cfg!(windows) { "exit /b 3" } else { "exit 3" }, &[]);

    assert_ne!(run.code, 0);
    assert_eq!(run.json["split"]["status"], 3, "{}", run.json);
    assert!(exists(&world, "reprobit.toml"));
}

#[test]
/// ONBOARD-4.
fn onboard_4_split_past_timeout_is_stopped() {
    let wait = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >nul"
    } else {
        "sleep 30"
    };

    let (_world, run) = split(wait, &["--timeout", "1"]);

    assert_ne!(run.code, 0);
    assert_eq!(run.json["split"]["timed_out"], true, "{}", run.json);
}

/// Appends `text` to the world's catalog.
fn extend_catalog(world: &World, text: &str) {
    let catalog = world.temp.path().join("catalog.toml");
    let old = fs::read_to_string(&catalog).expect("catalog");
    fs::write(&catalog, format!("{old}\n{text}")).expect("catalog");
}

/// TEMPLATE-4: a catalog's `splat-compilers` entry replaces the built-in splat option.
#[test]
fn template_4_catalog_names_splat_compiler() {
    let world = World::new();
    extend_catalog(
        &world,
        "[[splat-compilers]]\nmatches = \"ee-gcc\"\noption = \"MINE\"\n",
    );
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    let found = succeeds(&world.rbit(&["onboard", "game.elf", "--dir", "out"])).clone();

    assert_eq!(found["splitter"], "splat");
    assert!(
        read(&world, "splat.yaml")
            .lines()
            .any(|line| line == "  compiler: MINE")
    );
}

/// TEMPLATE-4: a catalog's `splitters` entry replaces the built-in splitter of a platform.
#[test]
fn template_4_catalog_names_splitter() {
    let world = World::new();
    extend_catalog(
        &world,
        "[[splitters]]\ntool = \"dtk\"\nplatforms = [\"ps2\"]\n",
    );
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    let found = succeeds(&world.rbit(&["onboard", "game.elf", "--dir", "out"])).clone();

    assert_eq!(found["splitter"], "dtk");
    assert!(exists(&world, "config.yml"));
    assert!(!exists(&world, "splat.yaml"));
}

/// Adds the catalog template `id` holding `files`, each pinned by SHA-256 and served from the
/// world's mirror.
fn fake_template(world: &World, id: &str, files: &[(&str, &str)]) {
    let mirror = world.temp.path().join("mirror").join(id);
    fs::create_dir_all(&mirror).expect("mirror");
    let mut entry = format!(
        "[tools.{id}]\nkind = \"template\"\nsummary = \"A skeleton\"\nversion = \"1\"\nverify = {{ "
    );
    let mut gets = String::new();
    for (name, body) in files {
        fs::write(mirror.join(name), body).expect("template file");
        let pin = hex::encode(Sha256::digest(body.as_bytes()));
        write!(entry, "{name:?} = \"{pin}\", ").expect("write to a string");
        write!(
            gets,
            "[[tools.{id}.get]]\nurl = {url:?}\nsha256 = \"{pin}\"\nas = {name:?}\n",
            url = mirror.join(name).display().to_string(),
        )
        .expect("write to a string");
    }
    entry.push_str("}\n");
    extend_catalog(world, &(entry + &gets));
}

const FAKE_SKELETON: &str = "[toolchain]\ncompiler = \"fake-cc\"\n";

/// A skeleton whose one step writes `game.elf`, the artifact of a target for `game.elf`.
const LINKED_SKELETON: &str = "[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"link\"\nprogram = \"fake-cc\"\nargs = []\ninputs = []\noutputs = [\"game.elf\"]\n";

/// TEMPLATE-2: `--template` writes the template's skeleton between the name and the target.
#[test]
fn template_2_onboard_starts_project_from_template() {
    let world = World::new();
    fake_template(
        &world,
        "fake-template",
        &[
            ("reprobit.toml", LINKED_SKELETON),
            ("template.toml", "splitter = \"splat\"\n"),
            ("NOTES.md", "read me\n"),
        ],
    );
    let elf = ps2_elf();
    fs::write(world.project().join("game.elf"), &elf).expect("binary");

    let found = succeeds(&world.rbit(&[
        "onboard",
        "game.elf",
        "--dir",
        "out",
        "--template",
        "fake-template",
    ]))
    .clone();

    let project: toml::Table = read(&world, "reprobit.toml").parse().expect("project");
    assert_eq!(project["name"].as_str(), Some("game"));
    assert_eq!(project["toolchain"]["compiler"].as_str(), Some("fake-cc"));
    let target = &project["target"][0];
    assert_eq!(target["reference"].as_str(), Some("reference/game.elf"));
    assert_eq!(
        target["sha256"].as_str(),
        Some(hex::encode(Sha256::digest(&elf)).as_str())
    );
    assert_eq!(read(&world, "NOTES.md"), "read me\n");
    assert!(!exists(&world, "template.toml"));
    assert_eq!(found["template"], "fake-template");
}

/// TEMPLATE-2: an id that is not a template fails before anything is written.
#[test]
fn template_2_non_template_id_fails_and_writes_nothing() {
    let world = World::new();
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    let run = world.rbit(&[
        "onboard",
        "game.elf",
        "--dir",
        "out",
        "--template",
        "fake-cc",
    ]);

    assert_ne!(run.code, 0);
    assert!(!exists(&world, "reprobit.toml"));
}

/// Runs `onboard <name> --dir out --template tpl` with `template.toml` holding `settings`.
fn templated(name: &str, bytes: &[u8], settings: &str) -> (World, Value) {
    let world = World::new();
    fake_template(
        &world,
        "tpl",
        &[
            ("reprobit.toml", FAKE_SKELETON),
            ("template.toml", settings),
        ],
    );
    fs::write(world.project().join(name), bytes).expect("binary");
    let found =
        succeeds(&world.rbit(&["onboard", name, "--dir", "out", "--template", "tpl"])).clone();
    (world, found)
}

/// TEMPLATE-3: the template's `splat-compiler` replaces the catalog's.
#[test]
fn template_3_template_names_splat_compiler() {
    let (world, found) = templated("game.elf", &ps2_elf(), "splat-compiler = \"TPL\"\n");

    assert_eq!(found["splitter"], "splat");
    assert!(
        read(&world, "splat.yaml")
            .lines()
            .any(|line| line == "  compiler: TPL")
    );
}

/// TEMPLATE-3: the template's `splitter` covers a platform the catalog names none for.
#[test]
fn template_3_template_names_splitter() {
    let (world, found) = templated(
        "app.exe",
        &pe_importing(&["Frobnicate"]),
        "splitter = \"splat\"\n",
    );

    assert_eq!(found["splitter"], "splat");
    assert!(exists(&world, "splat.yaml"));
}

/// Adds the shipped `ps2-mwccps2-cpp` files to the world's catalog as `shipped-mwccps2`.
fn shipped_mwccps2(world: &World) {
    let shipped =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/templates/ps2-mwccps2-cpp");
    let files: Vec<(String, String)> = fs::read_dir(&shipped)
        .expect("catalog/templates/ps2-mwccps2-cpp")
        .map(|entry| {
            let path = entry.expect("entry").path();
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            (name, fs::read_to_string(&path).expect("template file"))
        })
        .collect();
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    fake_template(world, "shipped-mwccps2", &borrowed);
}

/// TEMPLATE-6: the shipped `ps2-mwccps2-cpp` template puts its worker brief and mwcc rules in
/// the project.
#[test]
fn template_6_onboard_writes_worker_brief() {
    let world = World::new();
    shipped_mwccps2(&world);
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    succeeds(&world.rbit(&[
        "onboard",
        "game.elf",
        "--dir",
        "out",
        "--template",
        "shipped-mwccps2",
    ]));

    let brief = read(&world, "BRIEF.md");
    for marker in [
        "// COMPILER:",
        "// FLAGS:",
        "// FUNCTION:",
        "// DRAFT:",
        "src/scratch/",
    ] {
        assert!(brief.contains(marker), "BRIEF.md lacks {marker}");
    }
    assert_ne!(read(&world, "MWCC-RULES.md").trim(), "");
}

/// TEMPLATE-10: a target no step writes is a comment, so `rbit setup` accepts the project.
#[test]
fn template_10_target_without_producing_step_is_commented() {
    let (world, _) = templated("game.elf", &ps2_elf(), "");

    let text = read(&world, "reprobit.toml");
    let project: toml::Table = text.parse().expect("project");
    assert!(!project.contains_key("target"), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"# [[target]]"), "{text}");
    assert!(
        lines.contains(&"# reference = \"reference/game.elf\""),
        "{text}"
    );
}

/// TEMPLATE-10: a target a step writes stays live.
#[test]
fn template_10_target_with_producing_step_is_live() {
    let world = World::new();
    fake_template(
        &world,
        "tpl",
        &[("reprobit.toml", LINKED_SKELETON), ("template.toml", "")],
    );
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    succeeds(&world.rbit(&["onboard", "game.elf", "--dir", "out", "--template", "tpl"]));

    let project: toml::Table = read(&world, "reprobit.toml").parse().expect("project");
    assert_eq!(project["target"][0]["artifact"].as_str(), Some("game.elf"));
}

/// TEMPLATE-11: the shipped mwccps2 template names the splat compiler splat defines.
#[test]
fn template_11_mwccps2_template_names_mwccps2_splat_compiler() {
    let world = World::new();
    shipped_mwccps2(&world);
    fs::write(world.project().join("game.elf"), ps2_elf()).expect("binary");

    succeeds(&world.rbit(&[
        "onboard",
        "game.elf",
        "--dir",
        "out",
        "--template",
        "shipped-mwccps2",
    ]));

    assert!(
        read(&world, "splat.yaml")
            .lines()
            .any(|line| line == "  compiler: MWCCPS2")
    );
}
