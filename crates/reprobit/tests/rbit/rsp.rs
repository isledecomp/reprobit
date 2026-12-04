//! DECODE-8: a step's `isa` picks the decoder for code no object header marks, such as the
//! N64 RSP's microcode in a big-endian MIPS ELF.

use std::fs;

use object::{Architecture, BinaryFormat, Endianness};

use super::World;
use super::decoders::{Target, field, object_of};
#[cfg(unix)]
use super::permute::{permute_symbol, permute_world_of};
use super::score::unit_world;
use super::succeeds;

/// `addiu v0,a0,1`, `addiu v0,a0,2` and `addiu v1,a0,1` from GNU as 2.47 `-EB`, and
/// `vadd $v2,$v3,$v4` from armips at 62adab4 `.rsp`; the base MIPS set has no vector unit.
const RSP: Target = Target {
    name: "rsp",
    architecture: Architecture::Mips,
    endian: Endianness::Big,
    e_flags: 0x2000_0000,
    thumb: false,
    omf: false,
    format: BinaryFormat::Elf,
    base: &[0x24, 0x82, 0x00, 0x01],
    immediate: &[0x24, 0x82, 0x00, 0x02],
    register: &[0x24, 0x83, 0x00, 0x01],
    ret: &0x4a04_1890_u32.to_be_bytes(),
    mnemonics: ["addiu", "vadd"],
};

/// `vadd $v5,$v6,$v4` from armips at 62adab4: `RSP.ret` with two other registers.
const VADD_OTHER: [u8; 4] = 0x4a04_3150_u32.to_be_bytes();

/// Sets the world's one step, the last table of its project, to `isa`.
fn step_isa(world: &World, isa: &str) {
    let path = world.project().join("reprobit.toml");
    let text = fs::read_to_string(&path).expect("project");
    fs::write(&path, format!("{text}isa = \"{isa}\"\n")).expect("project");
}

/// A built unit world of `reference` and `built` whose step holds RSP code.
fn rsp_world(reference: &[u8], built: &[u8]) -> World {
    let world = unit_world(reference, built);
    step_isa(&world, "rsp");
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

/// Four instructions, and the same with the immediate of the first three changed.
fn near_pair() -> (Vec<u8>, Vec<u8>) {
    let reference = [RSP.base, RSP.base, RSP.base, RSP.ret];
    let built = [RSP.immediate, RSP.immediate, RSP.immediate, RSP.ret];
    (
        object_of(&RSP, &[("f", &reference)]),
        object_of(&RSP, &[("f", &built)]),
    )
}

#[test]
fn decode_8_step_isa_scores_rsp_vector_registers() {
    let reference = object_of(&RSP, &[("f", &[RSP.base, RSP.ret])]);
    let world = rsp_world(
        &reference,
        &object_of(&RSP, &[("f", &[RSP.base, &VADD_OTHER])]),
    );

    let run = world.rbit(&["score"]);

    assert_eq!(field(&run.json, "f", "distance"), 5, "{}", run.json);
}

#[test]
fn decode_8_claim_shows_rsp_vector_add() {
    let reference = object_of(&RSP, &[("f", &[RSP.base, RSP.ret])]);
    let world = rsp_world(&reference, &object_of(&RSP, &[("f", &[RSP.ret])]));

    let claim = succeeds(&world.rbit(&["claim", "--name", "f"])).clone();

    let lines: Vec<&str> = claim["assembly"]
        .as_array()
        .expect("assembly")
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    assert_eq!(lines.len(), 2, "{claim}");
    assert!(lines[1].starts_with("0004: vadd"), "{claim}");
}

#[test]
fn decode_8_triage_counts_rsp_near_miss() {
    let (reference, built) = near_pair();
    let world = rsp_world(&reference, &built);

    let run = world.rbit(&["triage"]);

    assert_eq!(
        succeeds(&run)["functions"][0]["reason"],
        "near",
        "{}",
        run.json
    );
}

/// Unix only, like the `permute` tests: the fake permuter is a shell script.
#[cfg(unix)]
#[test]
fn decode_8_permute_gate_passes_rsp_near_miss() {
    let (reference, built) = near_pair();
    let world = permute_world_of(&reference, &built);
    step_isa(&world, "rsp");

    let run = permute_symbol(&world, "f", None, &["--limit", "1", "--timeout", "30"]);

    assert_eq!(run.json["near"], true, "{}\n{}", run.json, run.stderr);
    assert_ne!(run.json["stop"], "gate", "{}", run.json);
}

#[test]
fn decode_8_unknown_isa_is_refused() {
    let reference = object_of(&RSP, &[("f", &[RSP.base, RSP.ret])]);
    let world = unit_world(&reference, &reference);
    step_isa(&world, "z80");

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    assert!(run.stderr.contains("z80"), "{}", run.stderr);
}
