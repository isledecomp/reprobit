//! DECODE-1 to DECODE-4: distance, Thumb placement, claim assembly, triage and the permute
//! gate on each RISC architecture. The encodings come from `llvm-mc -show-encoding`.

use std::fs;

use object::{
    Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind, SymbolScope, elf,
    write,
};
use serde_json::Value;

use super::permute::{permute_symbol, permute_world_of};
use super::score::unit_world;
use super::{World, succeeds};

/// One target: its object header and four encodings of the same shape.
struct Target {
    name: &'static str,
    architecture: Architecture,
    endian: Endianness,
    e_flags: u32,
    /// A Thumb function: its symbol's value has bit 0 set.
    thumb: bool,
    /// Adds 1 to a register.
    base: &'static [u8],
    /// `base` adding 2.
    immediate: &'static [u8],
    /// `base` writing another register.
    register: &'static [u8],
    ret: &'static [u8],
    /// The words of `base` and `ret` as the decoder spells them; SH has no text API, so its
    /// lines are the variant names.
    mnemonics: [&'static str; 2],
}

const TARGETS: [Target; 10] = [
    Target {
        name: "mipsel",
        architecture: Architecture::Mips,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        base: &[0x01, 0x00, 0x82, 0x24],
        immediate: &[0x02, 0x00, 0x82, 0x24],
        register: &[0x01, 0x00, 0x83, 0x24],
        ret: &[0x08, 0x00, 0xe0, 0x03],
        mnemonics: ["addiu", "jr"],
    },
    Target {
        name: "mips",
        architecture: Architecture::Mips,
        endian: Endianness::Big,
        e_flags: 0x2000_0000,
        thumb: false,
        base: &[0x24, 0x82, 0x00, 0x01],
        immediate: &[0x24, 0x82, 0x00, 0x02],
        register: &[0x24, 0x83, 0x00, 0x01],
        ret: &[0x03, 0xe0, 0x00, 0x08],
        mnemonics: ["addiu", "jr"],
    },
    Target {
        name: "powerpc",
        architecture: Architecture::PowerPc,
        endian: Endianness::Big,
        e_flags: 0,
        thumb: false,
        base: &[0x38, 0x63, 0x00, 0x01],
        immediate: &[0x38, 0x63, 0x00, 0x02],
        register: &[0x38, 0x83, 0x00, 0x01],
        ret: &[0x4e, 0x80, 0x00, 0x20],
        mnemonics: ["addi", "blr"],
    },
    Target {
        name: "arm",
        architecture: Architecture::Arm,
        endian: Endianness::Little,
        e_flags: 0x0500_0000,
        thumb: false,
        base: &[0x01, 0x00, 0x80, 0xe2],
        immediate: &[0x02, 0x00, 0x80, 0xe2],
        register: &[0x01, 0x10, 0x80, 0xe2],
        ret: &[0x1e, 0xff, 0x2f, 0xe1],
        mnemonics: ["add", "bx"],
    },
    Target {
        name: "thumb",
        architecture: Architecture::Arm,
        endian: Endianness::Little,
        e_flags: 0x0500_0000,
        thumb: true,
        base: &[0x01, 0x30],
        immediate: &[0x02, 0x30],
        register: &[0x01, 0x31],
        ret: &[0x70, 0x47],
        mnemonics: ["adds", "bx"],
    },
    Target {
        name: "aarch64",
        architecture: Architecture::Aarch64,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        base: &[0x00, 0x04, 0x00, 0x91],
        immediate: &[0x00, 0x08, 0x00, 0x91],
        register: &[0x01, 0x04, 0x00, 0x91],
        ret: &[0xc0, 0x03, 0x5f, 0xd6],
        mnemonics: ["add", "ret"],
    },
    // `mov #1,r4`, `mov #2,r4`, `mov #1,r5` and `rts`, little-endian as on the Dreamcast.
    Target {
        name: "sh4",
        architecture: Architecture::SuperH,
        endian: Endianness::Little,
        e_flags: 9,
        thumb: false,
        base: &[0x01, 0xe4],
        immediate: &[0x02, 0xe4],
        register: &[0x01, 0xe5],
        ret: &[0x0b, 0x00],
        mnemonics: ["MovImm", "Rts"],
    },
    // The same, big-endian as on the Saturn.
    Target {
        name: "sh2",
        architecture: Architecture::SuperH,
        endian: Endianness::Big,
        e_flags: 2,
        thumb: false,
        base: &[0xe4, 0x01],
        immediate: &[0xe4, 0x02],
        register: &[0xe5, 0x01],
        ret: &[0x00, 0x0b],
        mnemonics: ["MovImm", "Rts"],
    },
    // `addl $1,%eax`, `addl $2,%eax`, `addl $1,%ecx` and `ret`, assembled by clang for each
    // bitness (`clang -target i386-linux-gnu` and `x86_64-linux-gnu`) and read back with
    // `objdump -d`; both give the same bytes.
    Target {
        name: "x86",
        architecture: Architecture::I386,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        base: &[0x83, 0xc0, 0x01],
        immediate: &[0x83, 0xc0, 0x02],
        register: &[0x83, 0xc1, 0x01],
        ret: &[0xc3],
        mnemonics: ["add", "ret"],
    },
    Target {
        name: "x86_64",
        architecture: Architecture::X86_64,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        base: &[0x83, 0xc0, 0x01],
        immediate: &[0x83, 0xc0, 0x02],
        register: &[0x83, 0xc1, 0x01],
        ret: &[0xc3],
        mnemonics: ["add", "ret"],
    },
];

/// An ELF object for `target` of `(name, instructions)` functions.
fn elf_object(target: &Target, functions: &[(&str, &[&[u8]])]) -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Elf, target.architecture, target.endian);
    object.flags = object::FileFlags::Elf {
        os_abi: elf::ELFOSABI_NONE,
        abi_version: 0,
        e_flags: elf::FileFlags(target.e_flags),
    };
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    for (name, instructions) in functions {
        let code = instructions.concat();
        let value = object.append_section_data(text, &code, 4);
        object.add_symbol(write::Symbol {
            name: name.as_bytes().to_vec(),
            value: value | u64::from(target.thumb),
            size: code.len() as u64,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Section(text),
            flags: SymbolFlags::None,
        });
    }
    object.write().expect("object")
}

/// `rbit score` of `built` against `reference`.
fn score(world: &World, reference: &[u8], built: &[u8]) -> Value {
    fs::write(world.project().join("reference.o"), reference).expect("reference");
    fs::write(world.project().join("built.o"), built).expect("built");
    world.rbit(&["score", "reference.o", "built.o"]).json
}

/// The `field` of the scored symbol `name`.
fn field<'a>(run: &'a Value, name: &str, field: &str) -> &'a Value {
    run["symbols"]
        .as_array()
        .and_then(|symbols| symbols.iter().find(|item| item["name"] == name))
        .map_or(&Value::Null, |item| &item[field])
}

#[test]
fn decode_1_distance_weighs_edits_on_every_architecture() {
    let world = World::new();
    for target in &TARGETS {
        let shape = |middle: &'static [u8]| [target.base, middle, target.ret];
        let reference = elf_object(
            target,
            &[
                ("same", &shape(target.base)),
                ("imm", &shape(target.base)),
                ("reg", &shape(target.base)),
            ],
        );
        let built = elf_object(
            target,
            &[
                ("same", &shape(target.base)),
                ("imm", &shape(target.immediate)),
                ("reg", &shape(target.register)),
            ],
        );

        let run = score(&world, &reference, &built);

        let got: Vec<(&Value, &Value)> = ["same", "imm", "reg"]
            .iter()
            .map(|name| {
                (
                    field(&run, name, "distance"),
                    field(&run, name, "max_distance"),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (&0.into(), &300.into()),
                (&1.into(), &300.into()),
                (&5.into(), &300.into())
            ],
            "{}: {run}",
            target.name
        );
    }
}

/// DECODE-2
#[test]
fn decode_2_a_thumb_function_starts_at_its_even_address() {
    let world = World::new();
    let thumb = &TARGETS[4];
    let reference = elf_object(thumb, &[("f", &[thumb.base, thumb.base, thumb.ret])]);
    let built = elf_object(thumb, &[("f", &[thumb.base, thumb.immediate, thumb.ret])]);

    let run = score(&world, &reference, &built);

    assert_eq!(field(&run, "f", "reference_size"), 6, "{run}");
    assert_eq!(field(&run, "f", "distance"), 1, "{run}");
}

/// DECODE-3
#[test]
fn decode_3_a_claim_shows_each_architectures_assembly() {
    for target in &TARGETS {
        let reference = elf_object(target, &[("f", &[target.base, target.ret])]);
        let world = unit_world(&reference, &elf_object(target, &[("f", &[target.ret])]));
        succeeds(&world.rbit(&["setup"]));
        succeeds(&world.rbit(&["build"]));

        let claim = succeeds(&world.rbit(&["claim", "--name", "f"])).clone();

        let lines: Vec<&str> = claim["assembly"]
            .as_array()
            .expect("assembly")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let [base, ret] = target.mnemonics;
        let first = format!("0000: {base}");
        let second = format!("{:04x}: {ret}", target.base.len());
        assert_eq!(lines.len(), 2, "{}: {claim}", target.name);
        assert!(lines[0].starts_with(&first), "{}: {claim}", target.name);
        assert!(lines[1].starts_with(&second), "{}: {claim}", target.name);
    }
}

/// Four instructions, and the same with the immediate of the first three changed.
fn near_pair(target: &Target) -> (Vec<u8>, Vec<u8>) {
    let reference = [target.base, target.base, target.base, target.ret];
    let built = [
        target.immediate,
        target.immediate,
        target.immediate,
        target.ret,
    ];
    (
        elf_object(target, &[("f", &reference)]),
        elf_object(target, &[("f", &built)]),
    )
}

#[test]
fn decode_4_triage_counts_a_near_miss_on_every_architecture() {
    for target in &TARGETS {
        let (reference, built) = near_pair(target);
        let world = unit_world(&reference, &built);
        succeeds(&world.rbit(&["setup"]));
        succeeds(&world.rbit(&["build"]));

        let run = world.rbit(&["triage"]);

        let functions = succeeds(&run)["functions"].clone();
        assert_eq!(
            functions[0]["reason"], "near",
            "{}: {functions}",
            target.name
        );
    }
}

#[test]
fn decode_4_the_permute_gate_passes_a_near_miss_on_every_architecture() {
    for target in &TARGETS {
        let (reference, built) = near_pair(target);
        let world = permute_world_of(&reference, &built);

        let run = permute_symbol(&world, "f", None, &["--limit", "1", "--timeout", "30"]);

        assert_eq!(
            run.json["near"], true,
            "{}: {}\n{}",
            target.name, run.json, run.stderr
        );
        assert_ne!(run.json["stop"], "gate", "{}: {}", target.name, run.json);
    }
}
