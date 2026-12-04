//! DECODE-1 to DECODE-7: distance, Thumb placement, claim assembly, triage and the permute
//! gate on each architecture, and the OMF reader. The RISC encodings come from `llvm-mc
//! -show-encoding`; the x86 ones and the OMF records are checked in the unit tests.

use std::fs;

use object::{
    Architecture, BinaryFormat, Endianness, SymbolFlags, SymbolKind, SymbolScope, elf, write,
};
use serde_json::Value;

#[cfg(unix)]
use super::permute::{permute_symbol, permute_world_of};
use super::score::unit_world;
use super::{World, succeeds};

/// One target: its object header and four encodings of the same shape.
pub(crate) struct Target {
    pub(crate) name: &'static str,
    pub(crate) architecture: Architecture,
    pub(crate) endian: Endianness,
    pub(crate) e_flags: u32,
    /// A Thumb function: its symbol's value has bit 0 set.
    pub(crate) thumb: bool,
    /// An MS-DOS OMF object rather than an ELF one.
    pub(crate) omf: bool,
    /// The container, which picks the PowerPC set: ELF, or Mach-O for `AltiVec`.
    pub(crate) format: BinaryFormat,
    /// Adds 1 to a register.
    pub(crate) base: &'static [u8],
    /// `base` adding 2.
    pub(crate) immediate: &'static [u8],
    /// `base` writing another register.
    pub(crate) register: &'static [u8],
    /// The last instruction: a return, or for a MIPS core one only that core decodes.
    pub(crate) ret: &'static [u8],
    /// The words of `base` and `ret` as the decoder spells them; SH has no text API, so its
    /// lines are the variant names.
    pub(crate) mnemonics: [&'static str; 2],
}

const TARGETS: [Target; 16] = [
    Target {
        name: "mipsel",
        architecture: Architecture::Mips,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x01, 0x00, 0x82, 0x24],
        immediate: &[0x02, 0x00, 0x82, 0x24],
        register: &[0x01, 0x00, 0x83, 0x24],
        ret: &[0x08, 0x00, 0xe0, 0x03],
        mnemonics: ["addiu", "jr"],
    },
    // The PS2's EE and the PSP's Allegrex, picked by the ELF's machine flags. Each ends on a
    // word only its core decodes: `paddw v0,a0,a1` and `max v0,a0,a1`, as GNU as 2.47 with
    // `-march=r5900` and `-march=allegrex` writes them; the base MIPS set reads other words.
    Target {
        name: "r5900",
        architecture: Architecture::Mips,
        endian: Endianness::Little,
        e_flags: 0x0092_0000,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x01, 0x00, 0x82, 0x24],
        immediate: &[0x02, 0x00, 0x82, 0x24],
        register: &[0x01, 0x00, 0x83, 0x24],
        ret: &0x7085_1008_u32.to_le_bytes(),
        mnemonics: ["addiu", "paddw"],
    },
    Target {
        name: "allegrex",
        architecture: Architecture::Mips,
        endian: Endianness::Little,
        e_flags: 0x00a2_0000,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x01, 0x00, 0x82, 0x24],
        immediate: &[0x02, 0x00, 0x82, 0x24],
        register: &[0x01, 0x00, 0x83, 0x24],
        ret: &0x0085_102c_u32.to_le_bytes(),
        mnemonics: ["addiu", "max"],
    },
    // The PS1's R3000 with its GTE, picked by a little-endian MIPS I object. It ends on
    // `rtps`, which GNU as 2.47 with `-march=r3000` writes from `c2 0x180001`; the base MIPS
    // set reads it as a bare coprocessor 2 word.
    Target {
        name: "r3000",
        architecture: Architecture::Mips,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x01, 0x00, 0x82, 0x24],
        immediate: &[0x02, 0x00, 0x82, 0x24],
        register: &[0x01, 0x00, 0x83, 0x24],
        ret: &0x4a18_0001_u32.to_le_bytes(),
        mnemonics: ["addiu", "rtps"],
    },
    Target {
        name: "mips",
        architecture: Architecture::Mips,
        endian: Endianness::Big,
        e_flags: 0x2000_0000,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x38, 0x63, 0x00, 0x01],
        immediate: &[0x38, 0x63, 0x00, 0x02],
        register: &[0x38, 0x83, 0x00, 0x01],
        ret: &[0x4e, 0x80, 0x00, 0x20],
        mnemonics: ["addi", "blr"],
    },
    // The Xbox 360's Xenon from a 64-bit ELF and Mac OS X's AltiVec from Mach-O. Each ends on
    // `vaddubm 2,3,4`, as `llvm-mc -mattr=+altivec -show-encoding` 23.1.6 writes it for
    // `powerpc64-unknown-linux-gnu` and `powerpc-apple-darwin`; Gekko has no vector unit.
    Target {
        name: "xenon",
        architecture: Architecture::PowerPc64,
        endian: Endianness::Big,
        e_flags: 0,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x38, 0x63, 0x00, 0x01],
        immediate: &[0x38, 0x63, 0x00, 0x02],
        register: &[0x38, 0x83, 0x00, 0x01],
        ret: &[0x10, 0x43, 0x20, 0x00],
        mnemonics: ["addi", "vaddubm"],
    },
    Target {
        name: "altivec",
        architecture: Architecture::PowerPc,
        endian: Endianness::Big,
        e_flags: 0,
        thumb: false,
        omf: false,
        format: BinaryFormat::MachO,
        base: &[0x38, 0x63, 0x00, 0x01],
        immediate: &[0x38, 0x63, 0x00, 0x02],
        register: &[0x38, 0x83, 0x00, 0x01],
        ret: &[0x10, 0x43, 0x20, 0x00],
        mnemonics: ["addi", "vaddubm"],
    },
    Target {
        name: "arm",
        architecture: Architecture::Arm,
        endian: Endianness::Little,
        e_flags: 0x0500_0000,
        thumb: false,
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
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
        omf: false,
        format: BinaryFormat::Elf,
        base: &[0x83, 0xc0, 0x01],
        immediate: &[0x83, 0xc0, 0x02],
        register: &[0x83, 0xc1, 0x01],
        ret: &[0xc3],
        mnemonics: ["add", "ret"],
    },
    Target {
        name: "x86_16 (MS-DOS OMF)",
        architecture: Architecture::Unknown,
        endian: Endianness::Little,
        e_flags: 0,
        thumb: false,
        omf: true,
        format: BinaryFormat::Elf,
        // `mov ax,1`, `mov ax,2`, `mov cx,1` and `ret`, per `ndisasm -b 16`. A 32-bit
        // decoder reads `b8` with a 4-byte immediate and swallows the next instruction.
        base: &[0xb8, 0x01, 0x00],
        immediate: &[0xb8, 0x02, 0x00],
        register: &[0xb9, 0x01, 0x00],
        ret: &[0xc3],
        mnemonics: ["mov", "ret"],
    },
];

/// An object for `target` of `(name, instructions)` functions: ELF, or OMF where `target`
/// is MS-DOS.
pub(crate) fn object_of(target: &Target, functions: &[(&str, &[&[u8]])]) -> Vec<u8> {
    if target.omf {
        let functions: Vec<(&str, Vec<u8>)> = functions
            .iter()
            .map(|(name, instructions)| (*name, instructions.concat()))
            .collect();
        return omf_object(&functions, None);
    }
    let mut object = write::Object::new(target.format, target.architecture, target.endian);
    // Mach-O would prefix `_`; each target names its functions alike.
    object.mangling = write::Mangling::None;
    if target.format == BinaryFormat::Elf {
        object.flags = object::FileFlags::Elf {
            os_abi: elf::ELFOSABI_NONE,
            abi_version: 0,
            e_flags: elf::FileFlags(target.e_flags),
        };
    }
    let text = object.section_id(write::StandardSection::Text);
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

/// An OMF record of `kind` with `body` and its checksum.
fn omf_record(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![kind];
    bytes.extend_from_slice(&(u16::try_from(body.len() + 1).expect("length")).to_le_bytes());
    bytes.extend_from_slice(body);
    let sum = bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes.push(0u8.wrapping_sub(sum));
    bytes
}

/// A length-prefixed OMF name.
fn omf_name(name: &str) -> Vec<u8> {
    let mut bytes = vec![u8::try_from(name.len()).expect("name")];
    bytes.extend_from_slice(name.as_bytes());
    bytes
}

/// An OMF-86 object as the TIS specification lays it out: `THEADR`, `LNAMES`, one `_TEXT`
/// segment of class `CODE`, an optional external, one public name per function, the
/// functions' bytes as one `LEDATA`, a `FIXUPP` and `MODEND`. `fixup` is a 16-bit
/// self-relative field at that offset of the segment, targeting the named external.
fn omf_object(functions: &[(&str, Vec<u8>)], fixup: Option<(u16, &str)>) -> Vec<u8> {
    let code: Vec<u8> = functions
        .iter()
        .flat_map(|(_, bytes)| bytes.clone())
        .collect();
    let mut object = omf_record(0x80, &omf_name("test.c"));
    let names: Vec<u8> = ["", "CODE", "_TEXT"]
        .iter()
        .flat_map(|name| omf_name(name))
        .collect();
    object.extend(omf_record(0x96, &names));
    // Byte-aligned public segment; name 3 (`_TEXT`), class 2 (`CODE`), overlay 1.
    let mut segdef = vec![0x28];
    segdef.extend_from_slice(&(u16::try_from(code.len()).expect("size")).to_le_bytes());
    segdef.extend_from_slice(&[3, 2, 1]);
    object.extend(omf_record(0x98, &segdef));
    if let Some((_, external)) = fixup {
        let mut body = omf_name(external);
        body.push(0);
        object.extend(omf_record(0x8c, &body));
    }
    let mut publics = vec![0, 1];
    let mut offset = 0usize;
    for (name, bytes) in functions {
        publics.extend(omf_name(name));
        publics.extend_from_slice(&(u16::try_from(offset).expect("offset")).to_le_bytes());
        publics.push(0);
        offset += bytes.len();
    }
    object.extend(omf_record(0x90, &publics));
    let mut ledata = vec![1, 0, 0];
    ledata.extend_from_slice(&code);
    object.extend(omf_record(0xa0, &ledata));
    if let Some((at, _)) = fixup {
        // Self-relative, 16-bit offset; frame from the target; external 1; no displacement.
        let [high, low] = at.to_be_bytes();
        object.extend(omf_record(0x9c, &[0x84 | high, low, 0x56, 0x01]));
    }
    object.extend(omf_record(0x8a, &[0]));
    object
}

/// `rbit score` of `built` against `reference`.
fn score(world: &World, reference: &[u8], built: &[u8]) -> Value {
    fs::write(world.project().join("reference.o"), reference).expect("reference");
    fs::write(world.project().join("built.o"), built).expect("built");
    world.rbit(&["score", "reference.o", "built.o"]).json
}

/// The `field` of the scored symbol `name`.
pub(crate) fn field<'a>(run: &'a Value, name: &str, field: &str) -> &'a Value {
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
        let reference = object_of(
            target,
            &[
                ("same", &shape(target.base)),
                ("imm", &shape(target.base)),
                ("reg", &shape(target.base)),
            ],
        );
        let built = object_of(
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
fn decode_2_thumb_function_starts_at_even_address() {
    let world = World::new();
    let thumb = TARGETS
        .iter()
        .find(|target| target.thumb)
        .expect("a Thumb target");
    let reference = object_of(thumb, &[("f", &[thumb.base, thumb.base, thumb.ret])]);
    let built = object_of(thumb, &[("f", &[thumb.base, thumb.immediate, thumb.ret])]);

    let run = score(&world, &reference, &built);

    assert_eq!(field(&run, "f", "reference_size"), 6, "{run}");
    assert_eq!(field(&run, "f", "distance"), 1, "{run}");
}

/// DECODE-3
#[test]
fn decode_3_claim_shows_each_architectures_assembly() {
    for target in &TARGETS {
        let reference = object_of(target, &[("f", &[target.base, target.ret])]);
        let world = unit_world(&reference, &object_of(target, &[("f", &[target.ret])]));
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
        object_of(target, &[("f", &reference)]),
        object_of(target, &[("f", &built)]),
    )
}

#[test]
/// DECODE-4.
fn decode_4_triage_counts_near_miss_on_every_architecture() {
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

/// Unix only, like the `permute` tests: the fake permuter is a shell script.
#[cfg(unix)]
#[test]
fn decode_4_permute_gate_passes_near_miss_on_every_architecture() {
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

/// `_f` as `call _g; ret` (or `jmp` for opcode 0xe9) with the 2-byte field set to `field`, relocated against
/// `target`.
fn call_object(opcode: u8, field: [u8; 2], target: &str) -> Vec<u8> {
    omf_object(
        &[("_f", vec![opcode, field[0], field[1], 0xc3])],
        Some((1, target)),
    )
}

/// DECODE-5
#[test]
fn decode_5_omf_object_grades_each_public_function_of_code_segment() {
    let world = World::new();
    let both = |change: &[u8]| {
        omf_object(
            &[
                ("_a", [&[0x83, 0xc0, 0x01][..], &[0xc3]].concat()),
                ("_b", [change, &[0x83, 0xc0, 0x01], &[0xc3]].concat()),
            ],
            None,
        )
    };

    let run = score(&world, &both(&[0x40]), &both(&[0x40]));

    for name in ["_a", "_b"] {
        assert_eq!(field(&run, name, "grade"), "exact", "{name}: {run}");
        assert_eq!(field(&run, name, "distance"), 0, "{name}: {run}");
    }
    // `_a` ends where `_b` starts, 4 bytes; `_b` runs to the end of the segment, 5.
    assert_eq!(field(&run, "_a", "reference_size"), 4, "{run}");
    assert_eq!(field(&run, "_b", "reference_size"), 5, "{run}");
}

/// DECODE-6
#[test]
fn decode_6_fixup_masks_field_and_changed_instruction_is_difference() {
    let world = World::new();
    let reference = call_object(0xe8, [0x00, 0x00], "_g");

    let patched = score(&world, &reference, &call_object(0xe8, [0x34, 0x12], "_g"));
    let other_opcode = score(&world, &reference, &call_object(0xe9, [0x00, 0x00], "_g"));

    assert_eq!(field(&patched, "_f", "grade"), "reloc", "{patched}");
    assert_eq!(
        field(&other_opcode, "_f", "grade"),
        "different",
        "{other_opcode}"
    );
}

/// DECODE-7
#[test]
fn decode_7_truncated_omf_object_fails_and_grades_nothing() {
    let world = World::new();
    let whole = call_object(0xe8, [0, 0], "_g");
    fs::write(
        world.project().join("reference.o"),
        &whole[..whole.len() - 6],
    )
    .expect("reference");
    fs::write(world.project().join("built.o"), &whole).expect("built");

    let run = world.rbit(&["score", "reference.o", "built.o"]);

    assert_ne!(run.code, 0, "{}", run.stderr);
    assert!(run.stderr.contains("OMF object"), "{}", run.stderr);
    assert!(run.json["symbols"].is_null(), "{}", run.json);
}
