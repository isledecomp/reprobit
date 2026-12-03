//! Instruction decoding for every architecture a catalog compiler or a decomp.me platform
//! targets, each through its own maintained decoder crate. Every instruction yields an
//! opcode key, the registers it names and its text, so distance, triage and claims treat
//! each architecture alike.

use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Context, Result};
use object::{Architecture, BinaryFormat, Object as _};

/// `e_flags` bits that name the MIPS machine.
pub(crate) const EF_MIPS_MACH: u32 = 0x00ff_0000;
/// The PS2's R5900.
pub(crate) const EF_MIPS_MACH_5900: u32 = 0x0092_0000;
/// The PSP's Allegrex: binutils upstream and objdiff use `0x0084_0000`; pspdev's binutils
/// fork, which PSP homebrew builds with, uses `0x00a2_0000`.
pub(crate) const EF_MIPS_MACH_ALLEGREX: [u32; 2] = [0x0084_0000, 0x00a2_0000];

/// A MIPS core and the extension its decoder reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mips {
    /// The base instruction set, through MIPS III.
    Cpu,
    /// The PS1's R3000 with the GTE coprocessor.
    Gte,
    /// The PS2's Emotion Engine.
    R5900,
    /// The PSP's Allegrex with its VFPU.
    Allegrex,
    /// The N64's RSP microcode, which no object format marks.
    Rsp,
}

/// A PowerPC core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ppc {
    /// The `GameCube`'s Gekko and the Wii's Broadway, with paired singles.
    Gekko,
    /// The Xbox 360's Xenon: 64-bit, `AltiVec` and VMX128.
    Xenon,
    /// The G4 of PowerPC Mac OS X, with `AltiVec`.
    AltiVec,
}

/// The instruction set an object's code is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Isa {
    X86 {
        bitness: u32,
    },
    Mips {
        cpu: Mips,
        big: bool,
    },
    /// Big-endian PowerPC, the only order the catalog's targets use.
    PowerPc(Ppc),
    Arm {
        thumb: bool,
        big: bool,
    },
    Aarch64,
    /// SH-2 and SH-4: the decoder reads the superset.
    SuperH {
        big: bool,
    },
}

impl Isa {
    /// The instruction set of `file`'s code, or none for an architecture without a decoder.
    pub(crate) fn of(file: &object::File<'_>) -> Option<Self> {
        let big = !file.is_little_endian();
        let e_flags = match file.flags() {
            object::FileFlags::Elf { e_flags, .. } => e_flags,
            _ => object::elf::FileFlags(0),
        };
        Some(match file.architecture() {
            Architecture::I386 => Self::X86 { bitness: 32 },
            Architecture::X86_64 | Architecture::X86_64_X32 => Self::X86 { bitness: 64 },
            Architecture::Mips | Architecture::Mips64 | Architecture::Mips64_N32 => Self::Mips {
                cpu: mips(e_flags, big),
                big,
            },
            architecture @ (Architecture::PowerPc | Architecture::PowerPc64) if big => {
                Self::PowerPc(match file.format() {
                    BinaryFormat::Coff | BinaryFormat::Pe => Ppc::Xenon,
                    BinaryFormat::MachO => Ppc::AltiVec,
                    _ if architecture == Architecture::PowerPc64 => Ppc::Xenon,
                    _ => Ppc::Gekko,
                })
            }
            Architecture::Arm => Self::Arm { thumb: false, big },
            Architecture::Aarch64 | Architecture::Aarch64_Ilp32 => Self::Aarch64,
            Architecture::SuperH => Self::SuperH { big },
            _ => return None,
        })
    }

    /// The instruction set of the object `object_bytes` holds.
    pub(crate) fn of_object(object_bytes: &[u8]) -> Result<Option<Self>> {
        // OMF is the MS-DOS format, and its code is 16-bit x86; `object` reads no such object.
        if crate::binary::omf::is_omf(object_bytes) {
            return Ok(Some(Self::X86 { bitness: 16 }));
        }
        Ok(Self::of(
            &object::File::parse(object_bytes).context("in the object")?,
        ))
    }

    /// `named`, the set a step names, else the one the object's header selects.
    pub(crate) fn of_unit(named: Option<Self>, object_bytes: &[u8]) -> Result<Option<Self>> {
        match named {
            Some(isa) => Ok(Some(isa)),
            None => Self::of_object(object_bytes),
        }
    }

    /// The set a script names: `x86`, `x86_64`, `mips`, `mipsel`, `r3000`, `r5900`,
    /// `allegrex`, `rsp`, `ppc`, `xenon`, `altivec`, `arm`, `thumb`, `aarch64`, `sh` or `sh_be`.
    pub(crate) fn named(name: &str) -> Option<Self> {
        let mips = |cpu, big| Self::Mips { cpu, big };
        Some(match name {
            "x86" => Self::X86 { bitness: 32 },
            "x86_64" => Self::X86 { bitness: 64 },
            "mips" => mips(Mips::Cpu, true),
            "mipsel" => mips(Mips::Cpu, false),
            "r3000" => mips(Mips::Gte, false),
            "r5900" => mips(Mips::R5900, false),
            "allegrex" => mips(Mips::Allegrex, false),
            "rsp" => mips(Mips::Rsp, true),
            "ppc" => Self::PowerPc(Ppc::Gekko),
            "xenon" => Self::PowerPc(Ppc::Xenon),
            "altivec" => Self::PowerPc(Ppc::AltiVec),
            "arm" => Self::Arm {
                thumb: false,
                big: false,
            },
            "thumb" => Self::Arm {
                thumb: true,
                big: false,
            },
            "aarch64" => Self::Aarch64,
            "sh" => Self::SuperH { big: false },
            "sh_be" => Self::SuperH { big: true },
            _ => return None,
        })
    }

    /// This set in Thumb state when `thumb` is set and the set is ARM.
    pub(crate) fn thumb(self, thumb: bool) -> Self {
        match self {
            Self::Arm { big, .. } => Self::Arm { thumb, big },
            other => other,
        }
    }
}

/// The MIPS core an ELF's `e_flags` name. A little-endian MIPS I object is PS1 code, whose
/// only extension, the GTE, adds coprocessor 2 commands that IOP code never uses.
pub(crate) fn mips(e_flags: object::elf::FileFlags, big: bool) -> Mips {
    let machine = e_flags.0 & EF_MIPS_MACH;
    if machine == EF_MIPS_MACH_5900 {
        Mips::R5900
    } else if EF_MIPS_MACH_ALLEGREX.contains(&machine) {
        Mips::Allegrex
    } else if !big && e_flags.mips_arch() == object::elf::EF_MIPS_ARCH_1 {
        Mips::Gte
    } else {
        Mips::Cpu
    }
}

/// One decoded instruction: its opcode key, the registers it names, and its bytes.
#[derive(Debug)]
pub(crate) struct Decoded<'a> {
    pub(crate) op: u64,
    pub(crate) registers: Vec<u64>,
    pub(crate) bytes: &'a [u8],
}

/// `bytes` decoded as `isa`, one entry per instruction.
pub(crate) fn decode(isa: Isa, bytes: &[u8]) -> Vec<Decoded<'_>> {
    let mut decoded = Vec::new();
    walk(isa, bytes, |at, len, insn| {
        let bytes = bytes.get(at..at + len).unwrap_or_default();
        decoded.push(Decoded {
            op: insn.op(bytes),
            registers: insn.registers(),
            bytes,
        });
    });
    decoded
}

/// One instruction with its offset, text, opcode key and registers, owned.
#[derive(Debug)]
pub(crate) struct Line {
    pub(crate) offset: usize,
    pub(crate) bytes: Vec<u8>,
    pub(crate) text: String,
    pub(crate) op: u64,
    pub(crate) registers: Vec<u64>,
    /// The first immediate operand, or none.
    pub(crate) immediate: Option<i64>,
}

/// `bytes` decoded as `isa`, one [`Line`] per instruction.
pub(crate) fn lines(isa: Isa, bytes: &[u8]) -> Vec<Line> {
    let mut lines = Vec::new();
    walk(isa, bytes, |at, len, insn| {
        let slice = bytes.get(at..at + len).unwrap_or_default();
        lines.push(Line {
            offset: at,
            bytes: slice.to_vec(),
            text: insn.text(slice),
            op: insn.op(slice),
            registers: insn.registers(),
            immediate: insn.immediate(),
        });
    });
    lines
}

/// What one decoded instruction is: its opcode key, registers and first immediate.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) op: u64,
    pub(crate) registers: Vec<u64>,
    pub(crate) immediate: Option<i64>,
}

/// The facts of `bytes` when they are exactly one instruction a decoder reads, else none.
pub(crate) fn facts(isa: Isa, bytes: &[u8]) -> Option<Facts> {
    let mut found = None;
    let mut count = 0;
    walk(isa, bytes, |_, len, insn| {
        count += 1;
        if len == bytes.len() && !matches!(insn, Insn::Raw) {
            found = Some(Facts {
                op: insn.op(bytes),
                registers: insn.registers(),
                immediate: insn.immediate(),
            });
        }
    });
    found.filter(|_| count == 1)
}

/// `bytes` as text, one line per instruction with its offset.
pub(crate) fn listing(isa: Isa, bytes: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    walk(isa, bytes, |at, len, insn| {
        let bytes = bytes.get(at..at + len).unwrap_or_default();
        lines.push(format!("{at:04x}: {}", insn.text(bytes)));
    });
    lines
}

/// One instruction from whichever decoder read it.
enum Insn {
    X86(iced_x86::Instruction),
    Mips(rabbitizer::Instruction),
    Ppc(powerpc::Ins),
    Arm(unarm::Ins),
    A64(yaxpeax_arm::armv8::a64::Instruction),
    Sh(yaxpeax_superh::SuperHInstruction),
    /// Bytes no decoder reads: an invalid word, or a fragment shorter than one.
    Raw,
}

/// A stable key for `value`.
fn key(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn arm_options() -> unarm::Options {
    unarm::Options {
        extensions: unarm::Extensions::all(),
        ..unarm::Options::default()
    }
}

impl Insn {
    /// What the instruction does, apart from its operands. Raw bytes are their own key, so
    /// two differing ones never align.
    fn op(&self, bytes: &[u8]) -> u64 {
        match self {
            Self::X86(instruction) => key(&instruction.mnemonic()),
            Self::Mips(instruction) => key(&instruction.unique_id),
            Self::Ppc(ins) => u64::from(ins.op as u16),
            Self::Arm(ins) => u64::from(ins.discriminant()),
            Self::A64(instruction) => key(&std::mem::discriminant(&instruction.opcode)),
            Self::Sh(instruction) => key(&std::mem::discriminant(instruction)),
            Self::Raw => key(&bytes),
        }
    }

    /// The registers the instruction names, in operand order.
    fn registers(&self) -> Vec<u64> {
        match self {
            Self::X86(instruction) => x86_registers(instruction),
            Self::Mips(instruction) => mips_registers(instruction),
            Self::Ppc(ins) => ins
                .basic()
                .args_iter()
                .filter(|argument| {
                    use powerpc::Argument as A;
                    matches!(
                        argument,
                        A::GPR(_)
                            | A::FPR(_)
                            | A::SR(_)
                            | A::SPR(_)
                            | A::CRField(_)
                            | A::CRBit(_)
                            | A::GQR(_)
                            | A::VR(_)
                    )
                })
                .map(key)
                .collect(),
            Self::Arm(ins) => ins
                .defs()
                .iter()
                .chain(ins.uses().iter())
                .map(key)
                .collect(),
            Self::A64(instruction) => instruction
                .operands
                .iter()
                .flat_map(a64_registers)
                .collect(),
            Self::Sh(instruction) => sh_registers(*instruction),
            Self::Raw => Vec::new(),
        }
    }

    /// The first immediate operand as a signed integer. ARM and SH come from the derived
    /// `Debug` form, as their crates give no operand values: its first number.
    fn immediate(&self) -> Option<i64> {
        match self {
            Self::X86(instruction) => (0..instruction.op_count()).find_map(|operand| {
                use iced_x86::OpKind as K;
                matches!(
                    instruction.op_kind(operand),
                    K::Immediate8
                        | K::Immediate16
                        | K::Immediate32
                        | K::Immediate64
                        | K::Immediate8to16
                        | K::Immediate8to32
                        | K::Immediate8to64
                        | K::Immediate32to64
                )
                .then(|| instruction.immediate(operand).cast_signed())
            }),
            Self::Mips(instruction) => instruction
                .has_operand_alias(rabbitizer::OperandType::cpu_immediate)
                .then(|| i64::from(instruction.processed_immediate())),
            Self::Ppc(ins) => ins.basic().args_iter().find_map(|argument| match argument {
                powerpc::Argument::Simm(value) => Some(i64::from(value.0)),
                powerpc::Argument::Offset(value) => Some(i64::from(value.0)),
                powerpc::Argument::Uimm(value) => Some(i64::from(value.0)),
                _ => None,
            }),
            Self::Arm(ins) => first_number(&format!("{ins:?}")),
            Self::A64(instruction) => {
                use yaxpeax_arm::armv8::a64::Operand as O;
                instruction
                    .operands
                    .iter()
                    .find_map(|operand| match *operand {
                        O::Immediate(value) => Some(i64::from(value)),
                        O::Imm16(value) => Some(i64::from(value)),
                        O::Imm64(value) => Some(value.cast_signed()),
                        O::ImmShift(value, shift) => Some(i64::from(value) << shift),
                        _ => None,
                    })
            }
            Self::Sh(instruction) => first_number(&format!("{instruction:?}")),
            Self::Raw => None,
        }
    }

    fn text(&self, bytes: &[u8]) -> String {
        match self {
            Self::X86(instruction) => {
                use iced_x86::Formatter as _;
                let mut text = String::new();
                iced_x86::IntelFormatter::new().format(instruction, &mut text);
                text
            }
            Self::Mips(instruction) => instruction.disassemble(None, 0),
            Self::Ppc(ins) => ins.simplified().to_string(),
            Self::Arm(ins) => ins.display(&arm_options()).to_string(),
            Self::A64(instruction) => instruction.to_string(),
            // The crate formats no SH text; its derived form names the operation and operands.
            Self::Sh(instruction) => format!("{instruction:?}"),
            Self::Raw => hex::encode(bytes),
        }
    }
}

fn x86_registers(instruction: &iced_x86::Instruction) -> Vec<u64> {
    use iced_x86::OpKind;
    let mut named = Vec::new();
    for operand in 0..instruction.op_count() {
        match instruction.op_kind(operand) {
            OpKind::Register => named.push(key(&instruction.op_register(operand))),
            OpKind::Memory => {
                named.push(key(&instruction.memory_base()));
                named.push(key(&instruction.memory_index()));
            }
            _ => {}
        }
    }
    named
}

/// Each register operand as rabbitizer writes it; an operand with a base register gives
/// the base, and an immediate, label, code or flag gives nothing.
fn mips_registers(instruction: &rabbitizer::Instruction) -> Vec<u64> {
    use rabbitizer::OperandType as O;
    instruction
        .get_operands_slice()
        .iter()
        .filter_map(|operand| match operand {
            O::cpu_immediate_base
            | O::rsp_immediate_base
            | O::rsp_offset_rs
            | O::r4000allegrex_offset14_base
            | O::r4000allegrex_offset14_base_maybe_wb => Some(u64::from(instruction.get_rs())),
            O::cpu_sa
            | O::cpu_op
            | O::cpu_hint
            | O::cpu_code
            | O::cpu_code_lower
            | O::cpu_copraw
            | O::cpu_label
            | O::cpu_immediate
            | O::cpu_branch_target_label
            | O::rsp_hint
            | O::r3000gte_gbg
            | O::r3000gte_sf
            | O::r3000gte_mx
            | O::r3000gte_v
            | O::r3000gte_cv
            | O::r3000gte_lm
            | O::r4000allegrex_pos
            | O::r4000allegrex_size
            | O::r4000allegrex_size_plus_pos
            | O::r4000allegrex_imm3
            | O::r4000allegrex_vcmp_cond
            | O::r4000allegrex_vconstant
            | O::r4000allegrex_power_of_two
            | O::r4000allegrex_vfpu_cc_bit
            | O::r4000allegrex_bn
            | O::r4000allegrex_int16
            | O::r4000allegrex_float16
            | O::r5900_immediate5
            | O::r5900_immediate15 => None,
            register => Some(key(&register.disassemble(instruction, None))),
        })
        .collect()
}

fn a64_registers(operand: &yaxpeax_arm::armv8::a64::Operand) -> Vec<u64> {
    use yaxpeax_arm::armv8::a64::Operand as O;
    let kind = std::mem::discriminant(operand);
    let numbers: Vec<u16> = match *operand {
        O::Register(_, number)
        | O::RegisterPair(_, number)
        | O::SIMDRegister(_, number)
        | O::SIMDRegisterElements(_, number, _)
        | O::SIMDRegisterElementsLane(_, number, ..)
        | O::SIMDRegisterElementsMultipleLane(_, number, ..)
        | O::SIMDRegisterGroup(_, number, ..)
        | O::SIMDRegisterGroupLane(number, ..)
        | O::RegisterOrSP(_, number)
        | O::RegShift(_, _, _, number)
        | O::RegPreIndex(number, ..)
        | O::RegPostIndex(number, _)
        | O::SystemReg(number)
        | O::ControlReg(number) => vec![number],
        O::RegRegOffset(base, index, ..) | O::RegPostIndexReg(base, index) => vec![base, index],
        _ => Vec::new(),
    };
    numbers
        .into_iter()
        .map(|number| key(&(kind, number)))
        .collect()
}

/// The register fields of an SH instruction. The crate has no operand API, so they come
/// from its derived `Debug` form, whose fields are numbers for immediates and
/// displacements and identifiers for registers.
fn sh_registers(instruction: yaxpeax_superh::SuperHInstruction) -> Vec<u64> {
    format!("{instruction:?}")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .skip(1)
        .filter(|token| !token.starts_with(|c: char| c.is_ascii_digit()))
        .map(|token| key(&token))
        .collect()
}

/// The first decimal number in `debug`, a derived `Debug` form, with its sign. A digit that
/// ends an identifier, as in `R0`, is part of a name, not a number.
fn first_number(debug: &str) -> Option<i64> {
    let mut previous = ' ';
    for (at, c) in debug.char_indices() {
        if c.is_ascii_digit() && !(previous.is_ascii_alphanumeric() || previous == '_') {
            let end = debug[at..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(debug.len(), |len| at + len);
            let value: i64 = debug[at..end].parse().ok()?;
            return Some(if previous == '-' { -value } else { value });
        }
        previous = c;
    }
    None
}

/// Calls `visit(offset, length, instruction)` for each instruction of `bytes`.
fn walk(isa: Isa, bytes: &[u8], mut visit: impl FnMut(usize, usize, &Insn)) {
    match isa {
        Isa::X86 { bitness } => {
            let mut decoder =
                iced_x86::Decoder::new(bitness, bytes, iced_x86::DecoderOptions::NONE);
            while decoder.can_decode() {
                let at = decoder.position();
                let instruction = decoder.decode();
                visit(at, decoder.position() - at, &Insn::X86(instruction));
            }
        }
        Isa::Arm { thumb, big } => {
            let mode = if thumb {
                unarm::ParseMode::Thumb
            } else {
                unarm::ParseMode::Arm
            };
            let endian = if big {
                unarm::ParseEndian::Big
            } else {
                unarm::ParseEndian::Little
            };
            let mut parser = unarm::Parser::new(bytes, mode, endian, arm_options());
            loop {
                let at = parser.offset();
                let Some(ins) = parser.next() else {
                    if at < bytes.len() {
                        visit(at, bytes.len() - at, &Insn::Raw);
                    }
                    break;
                };
                visit(at, parser.offset().min(bytes.len()) - at, &Insn::Arm(ins));
            }
        }
        Isa::SuperH { big } => {
            for (index, chunk) in bytes.chunks(2).enumerate() {
                let insn = match <[u8; 2]>::try_from(chunk) {
                    Ok(half) => {
                        let word = if big {
                            u16::from_be_bytes(half)
                        } else {
                            u16::from_le_bytes(half)
                        };
                        yaxpeax_superh::SuperHInstruction::parse(word, false)
                            .map_or(Insn::Raw, Insn::Sh)
                    }
                    Err(_) => Insn::Raw,
                };
                visit(index * 2, chunk.len(), &insn);
            }
        }
        Isa::Mips { .. } | Isa::PowerPc(_) | Isa::Aarch64 => {
            for (index, chunk) in bytes.chunks(4).enumerate() {
                let insn =
                    <[u8; 4]>::try_from(chunk).map_or(Insn::Raw, |quad| word(isa, index * 4, quad));
                visit(index * 4, chunk.len(), &insn);
            }
        }
    }
}

/// The 4-byte instruction `quad` at offset `at`.
fn word(isa: Isa, at: usize, quad: [u8; 4]) -> Insn {
    match isa {
        Isa::Mips { cpu, big } => {
            let word = if big {
                u32::from_be_bytes(quad)
            } else {
                u32::from_le_bytes(quad)
            };
            let category = match cpu {
                Mips::Cpu => rabbitizer::InstrCategory::CPU,
                Mips::Gte => rabbitizer::InstrCategory::R3000GTE,
                Mips::R5900 => rabbitizer::InstrCategory::R5900,
                Mips::Allegrex => rabbitizer::InstrCategory::R4000ALLEGREX,
                Mips::Rsp => rabbitizer::InstrCategory::RSP,
            };
            let instruction =
                rabbitizer::Instruction::new(word, u32::try_from(at).unwrap_or(0), category);
            if instruction.is_valid() {
                Insn::Mips(instruction)
            } else {
                Insn::Raw
            }
        }
        Isa::PowerPc(core) => {
            let extensions = match core {
                Ppc::Gekko => powerpc::Extensions::gekko_broadway(),
                Ppc::Xenon => powerpc::Extensions::xenon(),
                Ppc::AltiVec => {
                    powerpc::Extensions::from_bitmask(powerpc::Extension::AltiVec.bitmask())
                }
            };
            let ins = powerpc::Ins::new(u32::from_be_bytes(quad), extensions);
            if ins.op == powerpc::Opcode::Illegal {
                Insn::Raw
            } else {
                Insn::Ppc(ins)
            }
        }
        Isa::Aarch64 => {
            use yaxpeax_arch::Decoder as _;
            let decoder = yaxpeax_arm::armv8::a64::InstDecoder::default();
            decoder
                .decode(&mut yaxpeax_arch::U8Reader::new(&quad))
                .map_or(Insn::Raw, Insn::A64)
        }
        Isa::X86 { .. } | Isa::Arm { .. } | Isa::SuperH { .. } => Insn::Raw,
    }
}

pub(crate) mod encode;

#[cfg(test)]
mod tests;
