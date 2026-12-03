//! The linker-script bits check: a verdict hook reads the linked reference's symbol
//! addresses, and `mips-elf-verdict` compares relocated HI16/LO16 fields with them.

#![cfg(test)]

use std::fs;

use object::{
    Architecture, BinaryFormat, Endianness, RelocationFlags, SectionKind, SymbolFlags, SymbolKind,
    SymbolScope, write,
};

use super::hooks::hook_key;
use super::score::{LINKED_PROJECT, linked_image, mips_object_with, unit_world};
use super::{Run, World, succeeds};

/// The catalog add-on `mips-elf-verdict`, as the repository ships it.
const MIPS_ELF_VERDICT: &[u8] =
    include_bytes!("../../../../catalog/addons/mips-elf-verdict/init.lua");

/// Where the map places `_sym`.
const SYM: u32 = 0x8012_3456;

/// `lui a0, hi; addiu a0, a0, lo`, little-endian, as a linker leaves them.
fn pair(hi: u16, lo: u16) -> Vec<u8> {
    let lui = 0x3c04_0000 | u32::from(hi);
    let addiu = 0x2484_0000 | u32::from(lo);
    [lui.to_le_bytes(), addiu.to_le_bytes()].concat()
}

/// The HI16 field a linker writes for `address`.
fn hi16(address: u32) -> u16 {
    u16::try_from((address.wrapping_add(0x8000)) >> 16).expect("16 bits")
}

/// A MIPS ELF object whose `_f` is `lui; addiu` with an HI16 and an LO16 relocation against
/// the undefined `_sym`.
fn built() -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    let code = pair(0, 0);
    let value = object.append_section_data(text, &code, 4);
    object.add_symbol(write::Symbol {
        name: b"_f".to_vec(),
        value,
        size: 8,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: write::SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    let target = object.add_symbol(write::Symbol {
        name: b"_sym".to_vec(),
        value: 0,
        size: 0,
        kind: SymbolKind::Data,
        scope: SymbolScope::Linkage,
        weak: false,
        section: write::SymbolSection::Undefined,
        flags: SymbolFlags::None,
    });
    for (offset, r_type) in [(0, object::elf::R_MIPS_HI16), (4, object::elf::R_MIPS_LO16)] {
        object
            .add_relocation(
                text,
                write::Relocation {
                    offset: value + offset,
                    symbol: target,
                    addend: 0,
                    flags: RelocationFlags::Elf { r_type },
                },
            )
            .expect("relocation");
    }
    object.write().expect("object")
}

/// A linked world whose image holds `code` for `_f`, with the verdict add-on `script` hooked
/// when given.
fn world(code: &[u8], script: Option<&[u8]>) -> World {
    let map = format!("_f = 0x100000; // size:0x8\n_sym = {SYM:#x};\n");
    world_of(&built(), code, &map, script)
}

/// A linked world whose image holds `code` for `_f`, built from `object` and graded against
/// `map`, with `script` hooked when given.
fn world_of(object: &[u8], code: &[u8], map: &str, script: Option<&[u8]>) -> World {
    let world = World::new();
    world.edit("reprobit.toml", LINKED_PROJECT);
    fs::write(world.project().join("main.c"), object).expect("source");
    fs::write(
        world.project().join("reference/game.elf"),
        linked_image(code),
    )
    .expect("image");
    world.edit("reference/symbols.txt", map);
    if let Some(script) = script {
        world.addon(script, "");
        hook_key(&world, "verdict", "[\"fake-addon\"]");
    }
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

fn row<'a>(run: &'a Run, name: &str) -> &'a serde_json::Value {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .find(|item| item["name"] == name)
        .expect("the symbol is graded")
}

/// ADDON-40: the bits of the mapped address are kept, and without the hook any bits grade `reloc`.
#[test]
fn addon_40_matching_address_bits_are_kept() {
    let code = pair(hi16(SYM), (SYM & 0xffff) as u16);

    let run = world(&code, Some(MIPS_ELF_VERDICT)).rbit(&["score"]);

    assert_eq!(
        row(&run, "_f")["grade"],
        "reloc",
        "{} {}",
        run.json,
        run.stderr
    );
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
}

/// ADDON-40: LO16 bits of another address demote the function, which grades `reloc` without the hook.
#[test]
fn addon_40_lo16_bits_of_another_address_are_demoted() {
    let code = pair(hi16(SYM), ((SYM + 0x10) & 0xffff) as u16);

    let plain = world(&code, None).rbit(&["score"]);
    assert_eq!(row(&plain, "_f")["grade"], "reloc", "{}", plain.json);

    let run = world(&code, Some(MIPS_ELF_VERDICT)).rbit(&["score"]);

    assert_eq!(
        row(&run, "_f")["grade"],
        "different",
        "{} {}",
        run.json,
        run.stderr
    );
    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert!(reason.contains("_sym"), "{reason}");
}

/// ADDON-40: HI16 bits of another address demote the function.
#[test]
fn addon_40_hi16_bits_of_another_address_are_demoted() {
    let code = pair(hi16(SYM) + 1, (SYM & 0xffff) as u16);

    let run = world(&code, Some(MIPS_ELF_VERDICT)).rbit(&["score"]);

    assert_eq!(
        row(&run, "_f")["grade"],
        "different",
        "{} {}",
        run.json,
        run.stderr
    );
    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert!(reason.contains("_sym"), "{reason}");
}

/// ADDON-40: a hook reads the map's addresses through `symbol_address`, and `nil` for a name it lacks.
#[test]
fn addon_40_hook_reads_symbol_address() {
    let script = br#"function verdict(input)
  return string.format("%d %s", input.symbol_address("_sym"), tostring(input.symbol_address("_nope")))
end"#;
    let code = pair(0, 0);

    let run = world(&code, Some(script)).rbit(&["score"]);

    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert_eq!(reason, format!("{SYM} nil"), "{}", run.json);
}

/// ADDON-40: a step graded against a reference object has no `symbol_address`.
#[test]
fn addon_40_reference_object_has_no_symbol_address() {
    let script = br#"function verdict(input)
  if input.symbol_address ~= nil then return "has symbol_address" end
  return nil
end"#;
    let object = built();
    let world = unit_world(&object, &object);
    world.addon(script, "");
    hook_key(&world, "verdict", "[\"fake-addon\"]");
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));

    let run = world.rbit(&["score"]);

    assert_eq!(
        row(&run, "_f")["grade"],
        "exact",
        "{} {}",
        run.json,
        run.stderr
    );
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
}

/// Where the map places `_sym` in the jump tests, inside the 256 MiB region of `_f`.
const JUMP_SYM: u32 = 0x0010_0100;

/// `jal`'s opcode and `j`'s, in the word's upper 6 bits.
const JAL: u32 = 0x0c00_0000;
const J: u32 = 0x0800_0000;

/// The map of the jump tests.
const JUMP_MAP: &str = "_f = 0x100000; // size:0x8\n_sym = 0x100100;\n";

/// `opcode` with the jump `target`'s field, then `nop`, little-endian.
fn jump(opcode: u32, target: u32) -> Vec<u8> {
    let word = opcode | ((target >> 2) & 0x03ff_ffff);
    [word.to_le_bytes(), [0; 4]].concat()
}

/// A MIPS ELF object whose `_f` is `jal` with `field` in its target bits and `nop`, with an
/// `R_MIPS_26` against `_sym`, or against the section symbol of `.text` when `section`.
fn jump_built(field: u32, section: bool) -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    let code = [(JAL | field).to_le_bytes(), [0; 4]].concat();
    let value = object.append_section_data(text, &code, 4);
    object.add_symbol(write::Symbol {
        name: b"_f".to_vec(),
        value,
        size: 8,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: write::SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    let target = if section {
        object.section_symbol(text)
    } else {
        object.add_symbol(write::Symbol {
            name: b"_sym".to_vec(),
            value: 0,
            size: 0,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Undefined,
            flags: SymbolFlags::None,
        })
    };
    object
        .add_relocation(
            text,
            write::Relocation {
                offset: value,
                symbol: target,
                addend: 0,
                flags: RelocationFlags::Elf {
                    r_type: object::elf::R_MIPS_26,
                },
            },
        )
        .expect("relocation");
    object.write().expect("object")
}

/// The score of `_f` for a linked `code`, built from `jump_built(field, section)` and graded
/// against `map`, with `hook` as the verdict or without it.
fn jump_run(code: &[u8], field: u32, section: bool, map: &str, hook: bool) -> Run {
    let script = hook.then_some(MIPS_ELF_VERDICT);
    world_of(&jump_built(field, section), code, map, script).rbit(&["score"])
}

/// ADDON-42: a `jal` to the mapped address is kept.
#[test]
fn addon_42_matching_jump_target_is_kept() {
    let run = jump_run(&jump(JAL, JUMP_SYM), 0, false, JUMP_MAP, true);

    assert_eq!(
        row(&run, "_f")["grade"],
        "reloc",
        "{} {}",
        run.json,
        run.stderr
    );
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
}

/// ADDON-42: the built field is an addend, so the target is `S` plus its value shifted by 2.
#[test]
fn addon_42_addend_moves_jump_target() {
    let run = jump_run(&jump(JAL, JUMP_SYM + 8), 2, false, JUMP_MAP, true);

    assert_eq!(
        row(&run, "_f")["grade"],
        "reloc",
        "{} {}",
        run.json,
        run.stderr
    );

    let wrong = jump_run(&jump(JAL, JUMP_SYM), 2, false, JUMP_MAP, true);

    assert_eq!(row(&wrong, "_f")["grade"], "different", "{}", wrong.json);
}

/// ADDON-42: a jump to another address demotes the function, which grades `reloc` without the hook.
#[test]
fn addon_42_other_jump_target_is_demoted() {
    let code = jump(JAL, JUMP_SYM + 4);

    let plain = jump_run(&code, 0, false, JUMP_MAP, false);
    assert_eq!(row(&plain, "_f")["grade"], "reloc", "{}", plain.json);

    let run = jump_run(&code, 0, false, JUMP_MAP, true);

    assert_eq!(
        row(&run, "_f")["grade"],
        "different",
        "{} {}",
        run.json,
        run.stderr
    );
    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert!(reason.contains("_sym"), "{reason}");
}

/// ADDON-42: a `j` where the built word is a `jal` demotes the function.
#[test]
fn addon_42_other_opcode_is_demoted() {
    let run = jump_run(&jump(J, JUMP_SYM), 0, false, JUMP_MAP, true);

    assert_eq!(
        row(&run, "_f")["grade"],
        "different",
        "{} {}",
        run.json,
        run.stderr
    );
}

/// ADDON-42: a relocation against a section symbol is left as the engine graded it.
#[test]
fn addon_42_section_symbol_jump_is_unchecked() {
    let run = jump_run(&jump(JAL, JUMP_SYM + 0x40), 0, true, JUMP_MAP, true);

    assert_eq!(
        row(&run, "_f")["grade"],
        "reloc",
        "{} {}",
        run.json,
        run.stderr
    );
}

/// ADDON-42: a target the map lacks is left as the engine graded it.
#[test]
fn addon_42_unmapped_jump_target_is_unchecked() {
    let run = jump_run(
        &jump(JAL, 0x0020_0000),
        0,
        false,
        "_f = 0x100000; // size:0x8\n",
        true,
    );

    assert_eq!(
        row(&run, "_f")["grade"],
        "reloc",
        "{} {}",
        run.json,
        run.stderr
    );
}

/// `addiu a1, a0, 4`: the same word as `ADDIU_4` with another destination register.
const ADDIU_OTHER_REGISTER: &[u8] = &[4, 0, 0x85, 0x24];
/// `addiu a0, a0, 4` and `addiu a0, a0, 8`.
const ADDIU_4: &[u8] = &[4, 0, 0x84, 0x24];
const ADDIU_8: &[u8] = &[8, 0, 0x84, 0x24];

/// A built MIPS world with `mips-elf-verdict` as the verdict and, when `scored`, the score.
fn mips_world(reference: &[u8], built: &[u8], scored: bool) -> World {
    let world = unit_world(reference, built);
    world.addon(MIPS_ELF_VERDICT, "");
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");
    let score = if scored {
        "score = \"fake-addon\"\n"
    } else {
        ""
    };
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nverdict = [\"fake-addon\"]\n{score}"),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

/// `_p` differs from its reference in one word, by a register, which the engine weighs more;
/// `_q` differs in two words, by immediates.
fn ranked_objects() -> (Vec<u8>, Vec<u8>) {
    let reference = mips_object_with(&[
        ("_p", ADDIU_4, None),
        ("_q", &[ADDIU_4, ADDIU_4].concat(), None),
    ]);
    let built = mips_object_with(&[
        ("_p", ADDIU_OTHER_REGISTER, None),
        ("_q", &[ADDIU_8, ADDIU_8].concat(), None),
    ]);
    (reference, built)
}

fn listed(run: &Run) -> Vec<&str> {
    run.json["functions"]
        .as_array()
        .expect("functions")
        .iter()
        .map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

/// ADDON-41: triage follows the word count with the hook, and the engine's order without it.
#[test]
fn addon_41_triage_ranks_by_differing_words() {
    let (reference, built) = ranked_objects();

    let plain = mips_world(&reference, &built, false).rbit(&["triage"]);
    assert_eq!(listed(&plain), ["_q", "_p"], "{}", plain.json);

    let run = mips_world(&reference, &built, true).rbit(&["triage"]);

    succeeds(&run);
    assert_eq!(listed(&run), ["_p", "_q"], "{}", run.json);
    let scored = mips_world(&reference, &built, true).rbit(&["score"]);
    assert_eq!(row(&scored, "_p")["score"], 1, "{}", scored.json);
    assert_eq!(row(&scored, "_q")["score"], 2, "{}", scored.json);
}

/// ADDON-41: a mismatch the verdict reports counts as one differing word.
#[test]
fn addon_41_relocation_mismatch_counts_one_word() {
    let target = Some(("_data", object::elf::R_MIPS_LO16));
    let reference = mips_object_with(&[("_f", ADDIU_4, target)]);
    let built = mips_object_with(&[("_f", ADDIU_8, target)]);

    let run = mips_world(&reference, &built, true).rbit(&["score"]);

    assert_eq!(row(&run, "_f")["grade"], "different", "{}", run.json);
    assert_eq!(row(&run, "_f")["score"], 1, "{} {}", run.json, run.stderr);
}
