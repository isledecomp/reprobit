//! Reordering a function's instructions, and proposing the order that turns a
//! built function into the reference one.

use anyhow::{Context, Result, ensure};
use reprobit_common::le;

use crate::coff::{Coff, Function};
use crate::schedule::Instruction;
use crate::{correspond, schedule};

fn decode(function: &Function) -> Result<Vec<Instruction>> {
    schedule::decode(&function.bytes, &function.barriers)
}

/// Writes `symbol`'s instructions in `order`, after checking it keeps
/// every dependence, and moves each relocation with its instruction.
pub(crate) fn reorder(bytes: &mut [u8], symbol: &str, order: &[usize]) -> Result<()> {
    let function = Coff::parse(bytes)?.function(symbol)?;
    let instructions = decode(&function)?;
    schedule::check(&instructions, order)?;
    let emitted = schedule::emit(&instructions, order)?;
    let mut code = Vec::with_capacity(function.bytes.len());
    let mut moved = Vec::new();
    for (&index, bytes) in order.iter().zip(emitted) {
        let instruction = &instructions[index];
        let range = instruction.start..instruction.start + instruction.bytes.len();
        for relocation in function
            .relocations
            .iter()
            .filter(|relocation| range.contains(&relocation.offset))
        {
            // A relocation entry holds a section offset.
            moved.push((
                relocation.entry,
                function.start + code.len() + relocation.offset - instruction.start,
            ));
        }
        code.extend(bytes);
    }
    ensure!(
        code.len() == function.bytes.len(),
        "the function has bytes after its last instruction"
    );
    bytes[function.file..function.file + code.len()].copy_from_slice(&code);
    for (entry, offset) in moved {
        le::put_u32(bytes, entry, u32::try_from(offset)?).context("the object is truncated")?;
    }
    Ok(())
}

/// The order that turns `built` into `reference`, when both hold the same
/// instructions with the same relocations, up to the displacements that
/// rebasing `[esp+d]` operands changes. When `loose`, instructions match by
/// form, whatever registers they name.
pub(crate) fn propose(
    built: &Function,
    reference: &Function,
    loose: bool,
) -> Result<Option<Vec<usize>>> {
    if built.bytes.len() != reference.bytes.len() {
        return Ok(None);
    }
    let (ours, theirs) = (decode(built)?, decode(reference)?);
    let key = |function: &Function, instruction: &Instruction| {
        let range = instruction.start..instruction.start + instruction.bytes.len();
        let relocations: Vec<_> = function
            .relocations
            .iter()
            .filter(|relocation| range.contains(&relocation.offset))
            .map(|relocation| {
                (
                    relocation.offset - instruction.start,
                    relocation.target.clone(),
                    relocation.kind,
                )
            })
            .collect();
        let shape = if loose {
            correspond::decode_at(&instruction.bytes, 0)
                .map_or_else(|_| String::new(), |decoded| correspond::form(&decoded))
                .into_bytes()
        } else {
            instruction.shape()
        };
        (shape, instruction.slot(), relocations)
    };
    let mut used = vec![false; ours.len()];
    let mut order = Vec::with_capacity(ours.len());
    for wanted in &theirs {
        let wanted = key(reference, wanted);
        let Some(index) =
            (0..ours.len()).find(|&index| !used[index] && key(built, &ours[index]) == wanted)
        else {
            return Ok(None);
        };
        used[index] = true;
        order.push(index);
    }
    let identity = order.iter().copied().eq(0..order.len());
    Ok((!identity
        && order.len() == ours.len()
        && schedule::check(&ours, &order).is_ok()
        && schedule::emit(&ours, &order).is_ok())
    .then_some(order))
}
