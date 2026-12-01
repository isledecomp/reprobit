//! Register renaming in compiled i386 objects: the one post-compile rewrite
//! `ReproBit` keeps from the Python engine's recipe families.
//!
//! Compilers of every era settle ties in register allocation differently,
//! so a function can compile to the reference except that `esi` and `edi`
//! trade places. A permutation of the registers every i386 calling
//! convention preserves (`ebx`, `esi`, `edi`) applied to a whole function
//! cannot change what the function does: its callers expect those registers
//! back unchanged, which the renamed saves and restores still guarantee, and
//! no caller or callee reads them as arguments or results.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, Result, bail, ensure};
use iced_x86::{
    Decoder, DecoderOptions, Encoder, FlowControl, InstructionInfoFactory, OpKind, Register,
};
use object::{
    Architecture, BinaryFormat, Object, ObjectSection, ObjectSymbol, RelocationTarget,
    SectionIndex, SymbolIndex, SymbolKind,
};
use reprobit_common::coff as layout;
use reprobit_common::le;

use crate::binary::{self, Function};

mod codeview;
mod dwarf;

/// Renamed registers, as `{ from = "to" }`.
pub(crate) type Registers = BTreeMap<String, String>;

/// The registers a function in `object_bytes` may permute. i386 ELF leaves
/// `ebx` out, because position-independent code calls through the PLT with
/// the GOT address in it.
pub(crate) fn renamable(object_bytes: &[u8]) -> Result<&'static [&'static str]> {
    let file = object::File::parse(object_bytes)?;
    ensure!(
        file.architecture() == Architecture::I386,
        "register renaming covers i386 objects; this one is {:?}",
        file.architecture()
    );
    Ok(match file.format() {
        BinaryFormat::Elf => &["esi", "edi"],
        BinaryFormat::Coff => &["ebx", "esi", "edi"],
        // Mach-O compact unwind records saved registers in a form that is
        // not renamed.
        format => bail!("register renaming covers COFF and ELF objects; this one is {format:?}"),
    })
}

/// Renames registers in functions of an object, code and debug records
/// alike: `CodeView` symbols and frame programs, DWARF locations, and
/// call-frame information, so debuggers and unwinders follow the code.
pub(crate) fn rename_object(
    mut bytes: Vec<u8>,
    functions: &BTreeMap<String, Registers>,
) -> Result<Vec<u8>> {
    let allowed = renamable(&bytes)?;
    let mut jobs = Vec::with_capacity(functions.len());
    for (symbol, registers) in functions {
        let context = || format!("cannot rename registers in {symbol}");
        let (at, function) = binary::locate(&bytes, symbol)?;
        let renamed = rename(&function, registers, allowed).with_context(context)?;
        bytes[at..at + renamed.len()].copy_from_slice(&renamed);
        let anchor = Anchor::find(&bytes, symbol)?;
        bytes = codeview::rename(bytes, &anchor, registers).with_context(context)?;
        jobs.push(dwarf::Job::new(symbol, anchor, registers));
    }
    // DWARF holds no offsets a CodeView rewrite moves, so every function's
    // records are walked once, after the last function's code changed.
    dwarf::rename(&mut bytes, &jobs)?;
    Ok(bytes)
}

/// Where a function starts, so debug records can be tied to it through the
/// relocations that point at it.
struct Anchor {
    symbol: SymbolIndex,
    section: SectionIndex,
    offset: u64,
}

impl Anchor {
    fn find(bytes: &[u8], name: &str) -> Result<Self> {
        let file = object::File::parse(bytes)?;
        let (symbol, section, offset) = binary::defined(&file, name)?;
        Ok(Self {
            symbol: symbol.index(),
            section: section.index(),
            offset,
        })
    }

    /// Offsets in `section` of relocations that point at the function's
    /// first byte, through its symbol or its section's. One anchor needs no
    /// lookup table, which costs more than the comparison it saves.
    fn offsets(
        &self,
        file: &object::File<'_>,
        section: &object::Section<'_, '_>,
    ) -> Result<Vec<usize>> {
        let data = section.data()?;
        let mut hits = Vec::new();
        for (offset, relocation) in section.relocations() {
            let RelocationTarget::Symbol(target) = relocation.target() else {
                continue;
            };
            let at = usize::try_from(offset)?;
            let addend = addend(data, at, &relocation);
            let hit = if target == self.symbol {
                addend == 0
            } else {
                file.symbol_by_index(target).is_ok_and(|symbol| {
                    symbol.kind() == SymbolKind::Section
                        && symbol.section_index() == Some(self.section)
                }) && addend == self.offset
            };
            if hit {
                hits.push(at);
            }
        }
        Ok(hits)
    }

    /// For each offset in `section` of a relocation that points at the first
    /// byte of one of `anchors`' functions, through its symbol or its
    /// section's, the index of that anchor.
    fn hits(
        anchors: &[&Self],
        file: &object::File<'_>,
        section: &object::Section<'_, '_>,
    ) -> Result<HashMap<usize, usize>> {
        let data = section.data()?;
        let by_symbol: HashMap<SymbolIndex, usize> = anchors
            .iter()
            .enumerate()
            .map(|(index, anchor)| (anchor.symbol, index))
            .collect();
        let by_place: HashMap<(SectionIndex, u64), usize> = anchors
            .iter()
            .enumerate()
            .map(|(index, anchor)| ((anchor.section, anchor.offset), index))
            .collect();
        let mut hits = HashMap::new();
        for (offset, relocation) in section.relocations() {
            let RelocationTarget::Symbol(target) = relocation.target() else {
                continue;
            };
            let at = usize::try_from(offset)?;
            let addend = addend(data, at, &relocation);
            let hit = match by_symbol.get(&target) {
                Some(&index) if addend == 0 => Some(index),
                _ => file
                    .symbol_by_index(target)
                    .ok()
                    .filter(|symbol| symbol.kind() == SymbolKind::Section)
                    .and_then(|symbol| symbol.section_index())
                    .and_then(|index| by_place.get(&(index, addend)).copied()),
            };
            if let Some(index) = hit {
                hits.insert(at, index);
            }
        }
        Ok(hits)
    }
}

/// The addend of `relocation`, at `at` in `data`: read from the section for a
/// format that keeps it there.
fn addend(data: &[u8], at: usize, relocation: &object::Relocation) -> u64 {
    if relocation.has_implicit_addend() {
        le::u32_at(data, at).map_or(0, u64::from)
    } else {
        relocation.addend().cast_unsigned()
    }
}

/// Replaces COFF section `index` with `data`, which grew by `by` bytes at
/// section offset `at`. The new data goes where the symbol table was, the
/// symbol table after it, and the section's relocations past `at` move with
/// their bytes; the old data stays behind, unreferenced.
fn coff_grow(
    mut bytes: Vec<u8>,
    index: SectionIndex,
    data: Vec<u8>,
    at: usize,
    by: usize,
) -> Result<Vec<u8>> {
    let word = |bytes: &[u8], at: usize| -> Result<usize> {
        le::u32_usize(bytes, at).context("truncated COFF header")
    };
    let half = |bytes: &[u8], at: usize| -> Result<usize> {
        le::u16_usize(bytes, at).context("truncated COFF header")
    };
    let put = |bytes: &mut [u8], at: usize, value: usize| -> Result<()> {
        le::put_u32(bytes, at, u32::try_from(value)?).context("truncated COFF header")
    };
    let symbols = word(&bytes, layout::SYMBOL_TABLE)?;
    let count = half(&bytes, layout::SECTION_COUNT)?;
    let header_at = |number: usize| -> Result<usize> {
        layout::section_header(&bytes, number).context("truncated COFF header")
    };
    ensure!(symbols > 0, "the object has no symbol table to move");
    for number in 0..count {
        let header = header_at(number)?;
        for field in [
            layout::SECTION_DATA,
            layout::SECTION_RELOCATIONS,
            layout::SECTION_LINES,
        ] {
            ensure!(
                word(&bytes, header + field)? <= symbols,
                "a section lies after the symbol table"
            );
        }
    }
    let header = header_at(index.0 - 1)?;
    let relocations = word(&bytes, header + layout::SECTION_RELOCATIONS)?;
    let relocation_count = half(&bytes, header + layout::SECTION_RELOCATION_COUNT)?;
    ensure!(
        word(&bytes, header + layout::SECTION_FLAGS)? & layout::RELOCATIONS_OVERFLOW == 0,
        "the section has more than 65535 relocations"
    );
    for entry in (0..relocation_count).map(|number| relocations + layout::RELOCATION * number) {
        let offset = word(&bytes, entry + layout::RELOCATION_OFFSET)?;
        if offset >= at {
            put(&mut bytes, entry + layout::RELOCATION_OFFSET, offset + by)?;
        }
    }
    put(&mut bytes, header + layout::SECTION_SIZE, data.len())?;
    put(&mut bytes, header + layout::SECTION_DATA, symbols)?;
    put(&mut bytes, layout::SYMBOL_TABLE, symbols + data.len())?;
    bytes.splice(symbols..symbols, data);
    Ok(bytes)
}

/// Every non-identity permutation of `names`, each without its fixed points.
pub(crate) fn permutations(names: &[&str]) -> Vec<Registers> {
    let mut orders: Vec<Vec<&str>> = vec![Vec::new()];
    for name in names {
        orders = orders
            .into_iter()
            .flat_map(|order| {
                (0..=order.len()).map(move |at| {
                    let mut next = order.clone();
                    next.insert(at, name);
                    next
                })
            })
            .collect();
    }
    orders
        .into_iter()
        .map(|order| {
            names
                .iter()
                .zip(order)
                .filter(|(from, to)| *from != to)
                .map(|(from, to)| ((*from).to_owned(), to.to_owned()))
                .collect::<Registers>()
        })
        .filter(|map| !map.is_empty())
        .collect()
}

/// Returns `function`'s bytes with `registers` renamed. It refuses a map
/// that is not a permutation of `allowed`, and any instruction it cannot
/// rename in place: one that uses a renamed register implicitly, such as
/// `rep movsd`, a byte register the target lacks, or an encoding whose length
/// would change. Relocated fields keep their bytes.
pub(crate) fn rename(
    function: &Function,
    registers: &Registers,
    allowed: &[&str],
) -> Result<Vec<u8>> {
    let table = registers
        .iter()
        .map(|(from, to)| {
            ensure!(
                allowed.contains(&from.as_str()) && allowed.contains(&to.as_str()) && from != to,
                "cannot rename {from} to {to}; a rename permutes {}",
                allowed.join(", ")
            );
            Ok((register(from)?, register(to)?))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    ensure!(
        table.keys().collect::<BTreeSet<_>>() == table.values().collect(),
        "the renamed registers {registers:?} are not a permutation"
    );
    let swap = |used: Register| -> Result<Register> {
        let Some(&to) = table.get(&used.full_register32()) else {
            return Ok(used);
        };
        match used.size() {
            4 => Ok(to),
            2 => Ok(match to {
                Register::EBX => Register::BX,
                Register::ESI => Register::SI,
                _ => Register::DI,
            }),
            _ => bail!("the function uses {used:?}, which {to:?} has no form of"),
        }
    };
    let mut info = InstructionInfoFactory::new();
    let mut renamed = Vec::with_capacity(function.bytes.len());
    let mut decoder = Decoder::with_ip(32, &function.bytes, 0, DecoderOptions::NONE);
    for mut instruction in &mut decoder {
        let at = instruction.ip();
        ensure!(
            !instruction.is_invalid(),
            "cannot decode the instruction at {at:#x}"
        );
        // Compilers place switch tables, and MSVC their byte index tables,
        // after the code that jumps through them; those bytes are data.
        ensure!(
            instruction.flow_control() != FlowControl::IndirectBranch,
            "the function jumps through a table at {at:#x}, so data may follow its code"
        );
        // A permutation hides a symmetric implicit use, such as `movsd`
        // reading both `esi` and `edi`, from any before-and-after
        // comparison, so each renamed register must be named by an operand.
        let used: Vec<Register> = info
            .info(&instruction)
            .used_registers()
            .iter()
            .map(|used| used.register().full_register32())
            .collect();
        let mut named = BTreeSet::new();
        for operand in 0..instruction.op_count() {
            match instruction.op_kind(operand) {
                OpKind::Register => {
                    named.insert(instruction.op_register(operand).full_register32());
                    instruction.set_op_register(operand, swap(instruction.op_register(operand))?);
                }
                OpKind::Memory => {
                    named.extend(
                        [instruction.memory_base(), instruction.memory_index()]
                            .map(Register::full_register32),
                    );
                    instruction.set_memory_base(swap(instruction.memory_base())?);
                    instruction.set_memory_index(swap(instruction.memory_index())?);
                }
                _ => {}
            }
        }
        if let Some(hidden) = used
            .iter()
            .find(|used| table.contains_key(used) && !named.contains(used))
        {
            bail!("the instruction at {at:#x} uses {hidden:?} implicitly");
        }
        let mut encoder = Encoder::new(32);
        encoder
            .encode(&instruction, at)
            .with_context(|| format!("cannot encode the renamed instruction at {at:#x}"))?;
        let bytes = encoder.take_buffer();
        ensure!(
            bytes.len() == instruction.len(),
            "renaming changes the length of the instruction at {at:#x}"
        );
        renamed.extend(bytes);
    }
    for (offset, _) in &function.relocations {
        let field = usize::try_from(*offset)?
            ..usize::try_from(*offset)?
                .saturating_add(4)
                .min(renamed.len());
        ensure!(
            renamed.get(field.clone()) == function.bytes.get(field),
            "renaming changes the relocated field at {offset:#x}"
        );
    }
    Ok(renamed)
}

fn register(name: &str) -> Result<Register> {
    Ok(match name {
        "ebx" => Register::EBX,
        "esi" => Register::ESI,
        "edi" => Register::EDI,
        _ => bail!(
            "{name} cannot be renamed; only ebx, esi, and edi are preserved by every i386 calling convention"
        ),
    })
}
