//! What an MSVC proposer needs to know about each instruction of a function,
//! as plain data: the facts the reorder, rename, exchange and region checkers
//! key on, so a script can propose without decoding bytes itself.

use iced_x86::{FlowControl, Instruction, Mnemonic, OpKind, Register};

use crate::correspond;

/// One i386 instruction and the facts the checkers derive from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    /// Offset of the instruction's first byte within the code.
    pub offset: usize,
    /// Length in bytes.
    pub len: usize,
    /// The mnemonic, such as `Mov`; `Invalid` for bytes that do not decode.
    pub mnemonic: String,
    /// The operand-form string `exchange` and `rename` compare: operation,
    /// length, immediates, branch target and any displacement off a register
    /// other than `esp`, without the registers.
    pub form: String,
    /// The registers the operands name, in operand order, as their full 32-bit
    /// names such as `eax` for `al`; a memory operand's base and index follow
    /// the operand.
    pub registers: Vec<String>,
    /// The displacement of the instruction's memory operand, if it has one.
    pub displacement: Option<i32>,
    /// How control leaves the instruction: `next`, `call`, `indirect_call`,
    /// `conditional_branch`, `unconditional_branch`, `indirect_branch`,
    /// `return`, `interrupt`, `xbegin_xabort_xend` or `exception`.
    pub flow: &'static str,
}

/// The name `register` has as a 32-bit register, in lower case.
fn name(register: Register) -> String {
    format!("{:?}", register.full_register32()).to_lowercase()
}

fn flow(instruction: &Instruction) -> &'static str {
    match instruction.flow_control() {
        FlowControl::Next => "next",
        FlowControl::UnconditionalBranch => "unconditional_branch",
        FlowControl::IndirectBranch => "indirect_branch",
        FlowControl::ConditionalBranch => "conditional_branch",
        FlowControl::Return => "return",
        FlowControl::Call => "call",
        FlowControl::IndirectCall => "indirect_call",
        FlowControl::Interrupt => "interrupt",
        FlowControl::XbeginXabortXend => "xbegin_xabort_xend",
        FlowControl::Exception => "exception",
    }
}

fn describe_one(instruction: &Instruction) -> Described {
    let mut registers = Vec::new();
    let mut displacement = None;
    for operand in 0..instruction.op_count() {
        match instruction.op_kind(operand) {
            OpKind::Register => registers.push(name(instruction.op_register(operand))),
            OpKind::Memory => {
                displacement.get_or_insert(instruction.memory_displacement32().cast_signed());
                for register in [instruction.memory_base(), instruction.memory_index()] {
                    if register != Register::None {
                        registers.push(name(register));
                    }
                }
            }
            _ => {}
        }
    }
    Described {
        offset: usize::try_from(instruction.ip()).unwrap_or_default(),
        len: instruction.len(),
        mnemonic: if instruction.mnemonic() == Mnemonic::INVALID {
            "Invalid".to_owned()
        } else {
            format!("{:?}", instruction.mnemonic())
        },
        form: correspond::form(instruction),
        registers,
        displacement,
        flow: flow(instruction),
    }
}

/// Describes each instruction of `code`, decoded as 32-bit x86 from offset 0.
/// Bytes that do not decode come out as `Invalid` instructions, so the list
/// covers the whole of `code`.
#[must_use]
pub fn describe(code: &[u8]) -> Vec<Described> {
    correspond::decoder(code, 0)
        .iter()
        .map(|instruction| describe_one(&instruction))
        .collect()
}

#[cfg(test)]
mod tests;
