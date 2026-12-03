//! SCAN-10: `rbit scan --draft` proposes a `reprobit.toml` from what the scan found.

use std::fs;

use object::{Architecture, BinaryFormat, Endianness, SectionKind, elf, write};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::{World, succeeds};
use super::pe_importing;

/// Runs `rbit scan <name> <extra>` on `bytes` saved as `name`.
fn scan_as(name: &str, bytes: &[u8], extra: &[&str]) -> Value {
    let world = World::new();
    fs::write(world.project().join(name), bytes).expect("binary");
    let mut args = vec!["scan", name, "--limit", "0"];
    args.extend(extra);
    succeeds(&world.rbit(&args)).clone()
}

/// A PS2 ELF whose `.comment` names GCC 2.95.2.
fn ps2_gcc_elf() -> Vec<u8> {
    let mut file = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    file.flags = object::FileFlags::Elf {
        os_abi: elf::OsAbi(0),
        abi_version: 0,
        e_flags: elf::FileFlags(0x0092_0000),
    };
    let text = file.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    file.append_section_data(text, &[0; 8], 4);
    let comment = file.add_section(Vec::new(), b".comment".to_vec(), SectionKind::OtherString);
    file.append_section_data(comment, b"\0GCC: (GNU) 2.95.2\0", 1);
    file.write().expect("elf")
}

#[test]
fn scan_10_named_compiler_picks_platform_compilers_and_drafts_project() {
    let elf = ps2_gcc_elf();

    let draft = scan_as("game.elf", &elf, &["--draft"])["draft"].clone();

    assert_eq!(draft["name"], "game");
    assert_eq!(draft["platform"], "ps2");
    assert_eq!(
        draft["candidates"],
        json!([
            "decompme/ps2/ee-gcc2.95.2-273a",
            "decompme/ps2/ee-gcc2.95.2-274",
            "decompme/ps2/iop-gcc2.95.2-102",
        ])
    );
    assert_eq!(draft["compiler"], "decompme/ps2/ee-gcc2.95.2-273a");
    let project: toml::Table = draft["toml"]
        .as_str()
        .expect("toml")
        .parse()
        .expect("parses");
    assert_eq!(project["name"].as_str(), Some("game"));
    assert_eq!(
        project["toolchain"]["compiler"].as_str(),
        Some("decompme/ps2/ee-gcc2.95.2-273a")
    );
    let target = &project["target"][0];
    assert_eq!(target["reference"].as_str(), Some("game.elf"));
    assert_eq!(
        target["sha256"].as_str(),
        Some(hex::encode(Sha256::digest(&elf)).as_str())
    );
}

#[test]
fn scan_10_with_no_named_compiler_draft_leaves_compiler_to_choose() {
    let draft = scan_as("app.exe", &pe_importing(&["Frobnicate"]), &["--draft"])["draft"].clone();

    assert_eq!(draft["platform"], "win32");
    assert_eq!(draft.get("compiler"), None);
    assert_eq!(draft["candidates"], json!([]));
    let project: toml::Table = draft["toml"]
        .as_str()
        .expect("toml")
        .parse()
        .expect("parses");
    assert_eq!(project["toolchain"].get("compiler"), None);
    assert_eq!(project["target"][0]["reference"].as_str(), Some("app.exe"));
}

#[test]
fn scan_10_without_flag_there_is_no_draft() {
    assert_eq!(scan_as("game.elf", &ps2_gcc_elf(), &[]).get("draft"), None);
}

/// The `draft.candidates` of `rbit scan --draft` on a PS2 GCC 2.95.2 ELF, with a catalog
/// that adds the ps2 compiler `xcc2.95.2` and `stems`, a `[compiler-stems]` table or nothing.
fn candidates_with_stems(stems: &str) -> Value {
    let world = World::new();
    let catalog = world.temp.path().join("catalog.toml");
    let entry = format!(
        "\n[tools.\"xcc2.95.2\"]\nkind = \"compiler\"\nversion = \"2.95.2\"\nruns = \"host\"\n\
         tags = [\"ps2\"]\nbin = {{ cc = \"cc\" }}\n{stems}"
    );
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog") + &entry,
    )
    .expect("catalog");
    fs::write(world.project().join("game.elf"), ps2_gcc_elf()).expect("binary");
    succeeds(&world.rbit(&["scan", "game.elf", "--limit", "0", "--draft"]))["draft"]["candidates"]
        .clone()
}

/// SCAN-11: a catalog stem lets a compiler named for its family match a differently spelled id.
#[test]
fn scan_11_catalog_stem_lets_compiler_name_match_family() {
    let listed = |candidates: &Value| {
        candidates
            .as_array()
            .expect("candidates")
            .iter()
            .any(|id| id == "xcc2.95.2")
    };

    assert!(listed(&candidates_with_stems(
        "\n[compiler-stems]\ngcc = [\"xcc\"]\n"
    )));
    assert!(!listed(&candidates_with_stems("")));
}
