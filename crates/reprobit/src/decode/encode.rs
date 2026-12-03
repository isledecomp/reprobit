//! Re-encoding one decoded instruction with other registers or another immediate. x86 goes
//! through iced-x86's encoder. The fixed-width sets have encoders in no maintained crate, so
//! the host searches the instruction's bit fields and keeps the first word its own decoder
//! reads back as exactly what was asked; a wrong field can never pass, as the decoder that
//! scores and claims the code is the judge.

use anyhow::{Context as _, Result, bail, ensure};

use super::{Facts, Isa, facts, key};

/// Widest register field any set has: Allegrex's VFPU names 128 registers.
const REGISTER_BITS: std::ops::RangeInclusive<u32> = 3..=7;
/// Widest immediate field: MIPS `j` and the ARM branches hold 26 bits.
const IMMEDIATE_BITS: u32 = 26;
/// Scales a field may store an immediate at: byte, halfword, word and doubleword offsets.
const SCALES: std::ops::RangeInclusive<u32> = 0..=3;

/// `bytes`, one instruction of `isa`, with `registers` and `immediate` in place of its own,
/// at the same length.
///
/// # Errors
///
/// Fails when `bytes` is not one instruction, when the register count differs, or when no
/// encoding of the same operation at the same length decodes to what was asked.
pub(crate) fn encode(
    isa: Isa,
    bytes: &[u8],
    registers: &[u64],
    immediate: Option<i64>,
) -> Result<Vec<u8>> {
    let base = facts(isa, bytes).context("the bytes are not one instruction")?;
    ensure!(
        registers.len() == base.registers.len(),
        "the instruction names {} registers, not {}",
        base.registers.len(),
        registers.len()
    );
    let want = Facts {
        op: base.op,
        registers: registers.to_vec(),
        immediate,
    };
    let encoded = match isa {
        Isa::X86 { bitness } => x86(bitness, bytes, &want)?,
        _ => search(isa, bytes, base, &want)?,
    };
    ensure!(
        facts(isa, &encoded).as_ref() == Some(&want),
        "no {}-byte encoding of the instruction has those registers and immediate",
        bytes.len()
    );
    Ok(encoded)
}

fn x86(bitness: u32, bytes: &[u8], want: &Facts) -> Result<Vec<u8>> {
    use iced_x86::{OpKind, Register};
    let register = |wanted: u64| {
        Register::values()
            .find(|register| key(register) == wanted)
            .context("a register key names no x86 register")
    };
    let mut instruction =
        iced_x86::Decoder::new(bitness, bytes, iced_x86::DecoderOptions::NONE).decode();
    // The same order `x86_registers` lists them in.
    let mut wanted = want.registers.iter().copied();
    let mut next = || wanted.next().context("fewer registers than operands");
    let mut immediate_set = false;
    for operand in 0..instruction.op_count() {
        match instruction.op_kind(operand) {
            OpKind::Register => instruction.set_op_register(operand, register(next()?)?),
            OpKind::Memory => {
                instruction.set_memory_base(register(next()?)?);
                instruction.set_memory_index(register(next()?)?);
            }
            OpKind::Immediate8
            | OpKind::Immediate16
            | OpKind::Immediate32
            | OpKind::Immediate64
            | OpKind::Immediate8to16
            | OpKind::Immediate8to32
            | OpKind::Immediate8to64
            | OpKind::Immediate32to64
                if !immediate_set =>
            {
                let value = want
                    .immediate
                    .context("the instruction's immediate is nil")?;
                instruction
                    .try_set_immediate_i64(operand, value)
                    .map_err(|error| anyhow::anyhow!("immediate {value}: {error}"))?;
                immediate_set = true;
            }
            _ => {}
        }
    }
    let mut encoder = iced_x86::Encoder::new(bitness);
    encoder
        .encode(&instruction, instruction.ip())
        .map_err(|error| anyhow::anyhow!("iced-x86 cannot encode it: {error}"))?;
    Ok(encoder.take_buffer())
}

/// Each register, then the immediate, by changing one bit field at a time, each step keeping
/// every other operand as it is.
fn search(isa: Isa, bytes: &[u8], base: Facts, want: &Facts) -> Result<Vec<u8>> {
    let layout = Layout::of(isa, bytes.len())?;
    let mut word = layout.read(bytes);
    let mut current = base;
    for index in 0..want.registers.len() {
        if current.registers[index] == want.registers[index] {
            continue;
        }
        let mut next = Facts {
            op: current.op,
            registers: current.registers.clone(),
            immediate: current.immediate,
        };
        next.registers[index] = want.registers[index];
        let candidates =
            REGISTER_BITS.flat_map(|width| (0..1u64 << width).map(move |value| (width, value)));
        word = layout
            .fit(isa, word, candidates, &next)
            .with_context(|| format!("no field holds register {}", index + 1))?;
        current = next;
    }
    if current.immediate != want.immediate {
        let Some(value) = want.immediate else {
            bail!("the instruction has an immediate, so it cannot be nil");
        };
        let candidates = (1..=IMMEDIATE_BITS.min(layout.bits)).flat_map(move |width| {
            SCALES.filter_map(move |scale| {
                let unit = 1i64 << scale;
                (value % unit == 0).then(|| (width, (value >> scale).cast_unsigned()))
            })
        });
        word = layout
            .fit(isa, word, candidates, want)
            .with_context(|| format!("no field holds immediate {value}"))?;
    }
    Ok(layout.write(word))
}

/// How a fixed-width instruction's bytes form one word whose bit fields the search sets.
struct Layout {
    bits: u32,
    big: bool,
    /// A 32-bit Thumb instruction: two halfwords, the first in the high bits.
    halves: bool,
}

impl Layout {
    fn of(isa: Isa, len: usize) -> Result<Self> {
        let big = match isa {
            Isa::Mips { big, .. } | Isa::Arm { big, .. } | Isa::SuperH { big } => big,
            Isa::PowerPc(_) => true,
            Isa::Aarch64 => false,
            Isa::X86 { .. } => bail!("x86 has no fixed width"),
        };
        let halves = matches!(isa, Isa::Arm { thumb: true, .. }) && len == 4;
        ensure!(
            len == 2 || len == 4,
            "a {len}-byte instruction has no fixed-width layout"
        );
        Ok(Self {
            bits: u32::try_from(len * 8)?,
            big,
            halves,
        })
    }

    fn half(&self, pair: [u8; 2]) -> u64 {
        u64::from(if self.big {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        })
    }

    fn read(&self, bytes: &[u8]) -> u64 {
        let pairs: Vec<u64> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| self.half(*pair))
            .collect();
        match (pairs.as_slice(), self.halves) {
            ([only], _) => *only,
            ([first, second], true) => first << 16 | second,
            ([high, low], false) if self.big => high << 16 | low,
            ([low, high], false) => high << 16 | low,
            _ => 0,
        }
    }

    fn write(&self, word: u64) -> Vec<u8> {
        let half = |value: u64| {
            let value = u16::try_from(value & 0xffff).unwrap_or_default();
            if self.big {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        };
        match (self.bits, self.halves) {
            (16, _) => half(word).to_vec(),
            (_, true) => [half(word >> 16), half(word)].concat(),
            _ if self.big => [half(word >> 16), half(word)].concat(),
            _ => [half(word), half(word >> 16)].concat(),
        }
    }

    /// The first `word` with one field of `(width, value)` set, at the lowest bit that works,
    /// that decodes to `want`.
    fn fit(
        &self,
        isa: Isa,
        word: u64,
        candidates: impl Iterator<Item = (u32, u64)>,
        want: &Facts,
    ) -> Option<u64> {
        for (width, value) in candidates {
            let mask = (1u64 << width) - 1;
            for low in 0..=self.bits.saturating_sub(width) {
                let trial = word & !(mask << low) | (value & mask) << low;
                if facts(isa, &self.write(trial)).as_ref() == Some(want) {
                    return Some(trial);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
