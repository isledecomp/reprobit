use object::{Architecture, BinaryFormat, Endianness, write};

use super::{Isa, Mips, Ppc, decode, listing, mips};

fn first(isa: Isa, bytes: &[u8]) -> String {
    listing(isa, bytes).remove(0)
}

const PS2: Isa = Isa::Mips {
    cpu: Mips::R5900,
    big: false,
};

#[test]
fn r5900_reads_a_parallel_add() {
    // `paddw v0,a0,a1` from mips-ps2-decompals-as -march=r5900.
    assert!(first(PS2, &0x7085_1008_u32.to_le_bytes()).contains("paddw"));
}

#[test]
fn r5900_parallel_adds_differ_in_their_destination_register() {
    let (one, other) = (0x7085_1008_u32.to_le_bytes(), 0x7085_1808_u32.to_le_bytes());
    let one = decode(PS2, &one).remove(0);
    let other = decode(PS2, &other).remove(0);

    assert_eq!(one.op, other.op);
    assert_ne!(one.registers, other.registers);
}

#[test]
fn allegrex_reads_max_where_the_base_set_reads_dadd() {
    let word = 0x0085_102c_u32.to_le_bytes();
    let as_cpu = Isa::Mips {
        cpu: Mips::Cpu,
        big: false,
    };
    let as_psp = Isa::Mips {
        cpu: Mips::Allegrex,
        big: false,
    };

    assert!(
        first(as_psp, &word).contains("max"),
        "{}",
        first(as_psp, &word)
    );
    assert!(
        first(as_cpu, &word).contains("dadd"),
        "{}",
        first(as_cpu, &word)
    );
}

#[test]
fn rsp_reads_a_vector_add() {
    let rsp = Isa::Mips {
        cpu: Mips::Rsp,
        big: true,
    };
    assert!(first(rsp, &0x4a03_1050_u32.to_be_bytes()).contains("vadd"));
}

#[test]
fn gte_reads_a_perspective_transform() {
    let gte = Isa::Mips {
        cpu: Mips::Gte,
        big: false,
    };
    assert!(first(gte, &0x4a18_0001_u32.to_le_bytes()).contains("rtps"));
}

#[test]
fn gekko_paired_adds_differ_in_their_destination_register() {
    let gekko = Isa::PowerPc(Ppc::Gekko);
    let (one, other) = (0x1022_182a_u32.to_be_bytes(), 0x1082_182a_u32.to_be_bytes());
    let one = decode(gekko, &one).remove(0);
    let other = decode(gekko, &other).remove(0);

    assert!(first(gekko, one.bytes).starts_with("0000: ps_add"));
    assert_eq!(one.op, other.op);
    assert_ne!(one.registers, other.registers);
}

#[test]
fn gekko_quantized_loads_differ_only_in_their_offset() {
    let gekko = Isa::PowerPc(Ppc::Gekko);
    let (one, other) = (0xe023_0008_u32.to_be_bytes(), 0xe023_000c_u32.to_be_bytes());
    let one = decode(gekko, &one).remove(0);
    let other = decode(gekko, &other).remove(0);

    assert_eq!(one.op, other.op);
    assert_eq!(one.registers, other.registers);
}

#[test]
fn xenon_reads_vmx128_where_gekko_does_not() {
    let word = 0x151e_301b_u32.to_be_bytes();

    assert!(first(Isa::PowerPc(Ppc::Xenon), &word).contains("vaddfp128"));
    assert!(!first(Isa::PowerPc(Ppc::Gekko), &word).contains("vaddfp128"));
}

#[test]
fn superh_moves_differ_in_immediate_or_register() {
    let sh = Isa::SuperH { big: true };
    let base = decode(sh, &[0xe4, 0x01]).remove(0);
    let immediate = decode(sh, &[0xe4, 0x02]).remove(0);
    let register = decode(sh, &[0xe5, 0x01]).remove(0);

    assert_eq!(base.op, immediate.op);
    assert_eq!(base.registers, immediate.registers);
    assert_eq!(base.op, register.op);
    assert_ne!(base.registers, register.registers);
}

#[test]
fn a_trailing_fragment_is_raw_bytes() {
    let lines = listing(PS2, &[0x08, 0x00, 0xe0, 0x03, 0xab, 0xcd]);

    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[1], "0004: abcd");
}

#[test]
fn thumb_decodes_two_byte_instructions() {
    let thumb = Isa::Arm {
        thumb: false,
        big: false,
    }
    .thumb(true);

    let lines = listing(thumb, &[0x01, 0x30, 0x70, 0x47]);

    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].starts_with("0002: bx"), "{lines:?}");
}

#[test]
fn mips_machine_follows_e_flags() {
    use object::elf::FileFlags;
    assert_eq!(mips(FileFlags(0x2092_0001), false), Mips::R5900);
    assert_eq!(mips(FileFlags(0x0084_0000), false), Mips::Allegrex);
    assert_eq!(mips(FileFlags(0x00a2_0000), false), Mips::Allegrex);
    assert_eq!(mips(FileFlags(0), false), Mips::Gte);
    assert_eq!(mips(FileFlags(0), true), Mips::Cpu);
    assert_eq!(mips(FileFlags(0x2000_0000), false), Mips::Cpu);
}

fn isa_of(format: BinaryFormat, architecture: Architecture, endian: Endianness) -> Option<Isa> {
    let mut object = write::Object::new(format, architecture, endian);
    object.add_section(Vec::new(), b".text".to_vec(), object::SectionKind::Text);
    let bytes = object.write().expect("object");
    Isa::of_object(&bytes).expect("parses")
}

#[test]
fn each_object_names_its_instruction_set() {
    use Architecture as A;
    use BinaryFormat as F;
    use Endianness as E;
    let cases = [
        (F::Coff, A::I386, E::Little, Some(Isa::X86 { bitness: 32 })),
        (F::Elf, A::X86_64, E::Little, Some(Isa::X86 { bitness: 64 })),
        (F::Elf, A::PowerPc, E::Big, Some(Isa::PowerPc(Ppc::Gekko))),
        (F::Elf, A::PowerPc64, E::Big, Some(Isa::PowerPc(Ppc::Xenon))),
        (
            F::MachO,
            A::PowerPc,
            E::Big,
            Some(Isa::PowerPc(Ppc::AltiVec)),
        ),
        (
            F::Elf,
            A::Arm,
            E::Little,
            Some(Isa::Arm {
                thumb: false,
                big: false,
            }),
        ),
        (F::Elf, A::Aarch64, E::Little, Some(Isa::Aarch64)),
        (F::Elf, A::SuperH, E::Big, Some(Isa::SuperH { big: true })),
        (F::Elf, A::Riscv32, E::Little, None),
    ];
    for (format, architecture, endian, isa) in cases {
        assert_eq!(
            isa_of(format, architecture, endian),
            isa,
            "{format:?} {architecture:?}"
        );
    }
}
