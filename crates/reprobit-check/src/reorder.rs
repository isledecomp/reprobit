//! Reordering a function's instructions, and proposing the order that turns a
//! built function into the reference one.

use anyhow::{Context, Result, ensure};
use reprobit_common::le;

use crate::coff::{Coff, Function};
use crate::schedule;
use crate::schedule::Instruction;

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
