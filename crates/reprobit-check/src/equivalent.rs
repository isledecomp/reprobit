//! `equivalent`: translation validation for a build whose bytes cannot match
//! its reference's, as when the compiler picked another encoding of the same
//! instruction. Each build instruction, renamed as `rename` would rename it,
//! must be the reference's instruction at the same index, and `correspond`
//! must accept the points, so Lean's `equivalent_sound` covers the verdict.

use anyhow::{Context, Result, ensure};
use iced_x86::{Instruction, InstructionInfoFactory, Mnemonic, OpKind, Register};

use crate::coff::Function;
use crate::correspond::{self, Point};
use crate::rename;

/// An operand as both encodings of one operation give it.
#[derive(Debug, PartialEq, Eq)]
enum Operand {
    Register(Register),
    Memory {
        segment: Register,
        base: Register,
        index: Register,
        scale: u32,
        displacement: u64,
    },
    /// Compared as a value, so an 8-bit form and a 32-bit form of one
    /// immediate agree.
    Immediate(u32),
    /// Compared by the instruction it reaches.
    Branch,
    Other(OpKind),
}

/// What `instruction` does, without its encoding.
#[derive(Debug, PartialEq, Eq)]
struct Operation {
    mnemonic: Mnemonic,
    operands: Vec<Operand>,
    size: iced_x86::MemorySize,
    prefixes: [bool; 3],
    segment: Register,
}

fn operation(instruction: &Instruction) -> Operation {
    let operands = (0..instruction.op_count())
        .map(|operand| match instruction.op_kind(operand) {
            OpKind::Register => Operand::Register(instruction.op_register(operand)),
            OpKind::Memory => Operand::Memory {
                segment: instruction.memory_segment(),
                base: instruction.memory_base(),
                index: instruction.memory_index(),
                scale: instruction.memory_index_scale(),
                displacement: instruction.memory_displacement64(),
            },
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64 => Operand::Branch,
            kind => instruction
                .try_immediate(operand)
                .map_or(Operand::Other(kind), |value| {
                    // Truncation keeps the low 32 bits, where a sign-extended
                    // 8-bit form and its 32-bit form agree.
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "32-bit code holds no wider immediate"
                    )]
                    Operand::Immediate(value as u32)
                }),
        })
        .collect::<Vec<_>>();
    // An `r/m` form names a memory size even when its operand is a register.
    let memory = operands
        .iter()
        .any(|operand| matches!(operand, Operand::Memory { .. }));
    Operation {
        mnemonic: instruction.mnemonic(),
        size: if memory {
            instruction.memory_size()
        } else {
            iced_x86::MemorySize::Unknown
        },
        operands,
        prefixes: [
            instruction.has_lock_prefix(),
            instruction.has_rep_prefix(),
            instruction.has_repne_prefix(),
        ],
        segment: instruction.segment_prefix(),
    }
}

/// The relocations inside `instruction`, each with the operand field it
/// patches: 0 for the displacement, 1 and 2 for the immediates.
fn relocations<'a>(
    function: &'a Function,
    instruction: &Instruction,
) -> Result<Vec<(usize, &'a str, u16)>> {
    let start = usize::try_from(instruction.ip())?;
    let bytes = function
        .bytes
        .get(start..start + instruction.len())
        .context("an instruction runs past the function")?;
    let constants = correspond::constants(bytes);
    let fields = [
        (
            constants.has_displacement(),
            constants.displacement_offset(),
        ),
        (constants.has_immediate(), constants.immediate_offset()),
        (constants.has_immediate2(), constants.immediate_offset2()),
    ];
    function
        .relocations
        .iter()
        .filter(|relocation| (start..start + instruction.len()).contains(&relocation.offset))
        .map(|relocation| {
            let field = fields
                .iter()
                .position(|&(present, offset)| present && start + offset == relocation.offset)
                .with_context(|| {
                    format!(
                        "the relocation at {:#x} patches no operand field",
                        relocation.offset
                    )
                })?;
            Ok((field, relocation.target.as_str(), relocation.kind))
        })
        .collect()
}

/// The index of the instruction an unrelocated branch in `instruction`
/// reaches, `None` without a branch operand.
fn target(decoded: &[Instruction], instruction: &Instruction) -> Result<Option<usize>> {
    let branches = (0..instruction.op_count()).any(|operand| {
        matches!(
            instruction.op_kind(operand),
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
        )
    });
    if !branches {
        return Ok(None);
    }
    decoded
        .iter()
        .position(|other| other.ip() == instruction.near_branch_target())
        .with_context(|| {
            format!(
                "the branch at {:#x} leaves the function without a relocation naming where",
                instruction.ip()
            )
        })
        .map(Some)
}

/// Checks that `built` computes what `reference` does (Lean
/// `equivalent_sound`), or names the first instruction where that is not
/// shown.
pub(crate) fn check(built: &Function, reference: &Function) -> Result<()> {
    let (ours, theirs) = (rename::body(&built.bytes)?, rename::body(&reference.bytes)?);
    ensure!(
        ours.len() == theirs.len(),
        "the build has {} instructions where the reference has {}",
        ours.len(),
        theirs.len()
    );
    let mut info = InstructionInfoFactory::new();
    let mut points = Vec::with_capacity(ours.len());
    for (index, (our, their)) in ours.iter().zip(&theirs).enumerate() {
        let at = their.ip();
        let rho = rename::between(our, their).with_context(|| {
            format!("the reference's instruction at {at:#x} is another operation")
        })?;
        let ours_relocated = relocations(built, our)?;
        ensure!(
            ours_relocated == relocations(reference, their)?,
            "the reference's instruction at {at:#x} relocates other fields or symbols"
        );
        let relocated = !ours_relocated.is_empty();
        if !relocated {
            ensure!(
                target(&ours, our)? == target(&theirs, their)?,
                "the reference's branch at {at:#x} reaches another instruction"
            );
        }
        let point = Point::new(&mut info, &ours, index, relocated, rho)?;
        let renamed = rename::encode(our, &point, &mut info)
            .with_context(|| format!("cannot rename the build's instruction at {:#x}", our.ip()))?;
        ensure!(
            operation(&correspond::decode_at(&renamed, our.ip())?) == operation(their),
            "the reference's instruction at {at:#x} is another operation"
        );
        points.push(point);
    }
    let entries = correspond::entries(&ours, built)?;
    ensure!(
        entries == correspond::entries(&theirs, reference)?,
        "code outside the function enters the build and the reference at other instructions"
    );
    correspond::check(&points, &ours, &entries)
}
