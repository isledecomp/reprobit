//! Instruction distance: how many weighted edits turn a built x86 function
//! into its reference. The weights follow asm-differ's, which decomp.me
//! ranks by: a changed immediate or displacement costs 1, a changed register
//! 5, an instruction that moved 60, and one inserted or deleted 100. A score
//! of 0 means the instructions agree; only `rbit verify` certifies a match.

use iced_x86::{Decoder, DecoderOptions, Instruction, OpKind, Register};

const IMMEDIATE: u64 = 1;
const REGISTER: u64 = 5;
const MOVED: u64 = 60;
const EDIT: u64 = 100;

/// Alignment-table cells one function pair may use, about 64 MiB of `u32`.
/// A larger pair gets no distance rather than stall the score.
const CELLS: usize = 1 << 24;

/// One decoded instruction and its bytes.
struct Decoded<'a> {
    instruction: Instruction,
    bytes: &'a [u8],
}

fn decode(bitness: u32, bytes: &[u8]) -> Vec<Decoded<'_>> {
    let mut decoder = Decoder::new(bitness, bytes, DecoderOptions::NONE);
    let mut decoded = Vec::new();
    while decoder.can_decode() {
        let start = decoder.position();
        let instruction = decoder.decode();
        let end = decoder.position();
        decoded.push(Decoded {
            instruction,
            bytes: bytes.get(start..end).unwrap_or_default(),
        });
    }
    decoded
}

/// The registers an instruction names, in operand order.
fn registers(instruction: &Instruction) -> Vec<Register> {
    let mut named = Vec::new();
    for operand in 0..instruction.op_count() {
        match instruction.op_kind(operand) {
            OpKind::Register => named.push(instruction.op_register(operand)),
            OpKind::Memory => {
                named.push(instruction.memory_base());
                named.push(instruction.memory_index());
            }
            _ => {}
        }
    }
    named
}

/// The distance of an empty function from `reference`: every instruction inserted.
pub(crate) fn max(bitness: u32, reference: &[u8]) -> u64 {
    EDIT * u64::try_from(decode(bitness, reference).len()).unwrap_or(u64::MAX / EDIT)
}

/// `(distance, max)` from `built` to `reference`, both with relocated fields
/// cleared, or `None` when the pair is too large to align.
pub(crate) fn between(bitness: u32, reference: &[u8], built: &[u8]) -> Option<(u64, u64)> {
    let wanted = decode(bitness, reference);
    let got = decode(bitness, built);
    let width = got.len() + 1;
    if (wanted.len() + 1).checked_mul(width)? > CELLS {
        return None;
    }
    // Longest common run of mnemonics, so a pair that differs only in its
    // operands aligns and is charged by what differs.
    let same =
        |i: usize, j: usize| wanted[i].instruction.mnemonic() == got[j].instruction.mnemonic();
    let mut table = vec![0_u32; (wanted.len() + 1) * width];
    for i in (0..wanted.len()).rev() {
        for j in (0..got.len()).rev() {
            table[i * width + j] = if same(i, j) {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j, mut distance) = (0, 0, 0);
    let (mut deleted, mut inserted) = (Vec::new(), Vec::new());
    while i < wanted.len() && j < got.len() {
        if same(i, j) {
            let (left, right) = (&wanted[i], &got[j]);
            if left.bytes != right.bytes {
                distance += if registers(&left.instruction) == registers(&right.instruction) {
                    IMMEDIATE
                } else {
                    REGISTER
                };
            }
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            deleted.push(wanted[i].bytes);
            i += 1;
        } else {
            inserted.push(got[j].bytes);
            j += 1;
        }
    }
    deleted.extend(wanted[i..].iter().map(|item| item.bytes));
    inserted.extend(got[j..].iter().map(|item| item.bytes));
    // A deleted instruction that reappears elsewhere moved: one reorder, not
    // a deletion and an insertion.
    for bytes in deleted {
        distance += match inserted.iter().position(|other| *other == bytes) {
            Some(at) => {
                inserted.swap_remove(at);
                MOVED
            }
            None => EDIT,
        };
    }
    distance += EDIT * u64::try_from(inserted.len()).unwrap_or(u64::MAX / EDIT);
    Some((distance, EDIT * u64::try_from(wanted.len()).ok()?))
}
