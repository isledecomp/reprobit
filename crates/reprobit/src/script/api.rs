//! The global `rbit` a script sees. A script reaches objects only through it:
//! `rbit` reads each object's bytes itself and hands the script a [`Handle`],
//! so no path, file or `io` is ever in a script's reach, and each rewrite goes
//! through the Rust checker.
//!
//! - `rbit.decode(handle_or_isa, bytes)` returns one table per instruction:
//!   `offset`, `bytes`, `text`, `op` (the opcode key, as hex text) and
//!   `registers` (register keys, as hex text). On 32-bit x86 each also has
//!   `mnemonic`, `form`, `regs` (full 32-bit register names), `displacement`
//!   (or `nil`) and `flow`, as `reprobit_check::describe` gives them.
//!   `handle_or_isa` is a handle, or an instruction set's name, see
//!   [`Isa::named`].
//!   Each also has `immediate`, its first immediate operand, or `nil`.
//! - `rbit.encode(handle_or_isa, instruction)` re-encodes a row `rbit.decode`
//!   returned, with its `registers` or `immediate` changed, at the same length,
//!   or returns `nil, reason`.
//! - `rbit.patch(handle, symbol, offset, bytes)` returns a new handle whose
//!   function holds `bytes` at `offset`, or `nil, reason` past the function's
//!   end or over a relocated field.
//! - `rbit.rewrite(handle, args)` returns a new handle when the checker
//!   accepts the rewrite `args`, such as `{"schedule", "--symbol", "_f",
//!   "--order", "1,0,2"}`, or `nil, reason` when it refuses. It writes no file.
//! - `handle:symbols()` lists `{name, address, size, kind}`, and
//!   `handle:sections()` lists `{name, address, size, kind}`.
//! - `handle:bytes(symbol)` returns the function's bytes as a string, and
//!   `handle:relocations(symbol)` lists its `{offset, target, kind, raw, addend}`
//!   (`offset` within the function, `raw` the format's own type number, `addend`
//!   the explicit addend of a RELA entry, or `nil` where the format keeps it in
//!   the relocated field, which the script reads from `handle:bytes`); each
//!   is `nil, reason` for a symbol the object lacks.
//! - `handle:data(symbol)` returns `{bytes, size, relocations}` for a symbol
//!   defined outside a code section, with a size: its contents as a string, and
//!   the rows `handle:relocations` gives, `offset` within the symbol; it is
//!   `nil, reason` for a function, a symbol without a size or one the object lacks.

use std::sync::Arc;

use anyhow::Context as _;
use mlua::{Lua, Table, UserData, UserDataMethods, UserDataRef, Value};
use object::{Object, ObjectSection, ObjectSymbol};

use crate::binary::{defined, function, locate};
use crate::decode::{self, Isa};

/// An object `rbit` read, which a script holds without any way to its file.
#[derive(Debug, Clone)]
pub(crate) struct Handle(Arc<[u8]>);

impl Handle {
    /// A handle on the object in `bytes`.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes.into())
    }

    /// The object's bytes.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn file(&self) -> mlua::Result<object::File<'_>> {
        object::File::parse(self.bytes())
            .map_err(|error| mlua::Error::runtime(format!("in the object: {error}")))
    }
}

/// A lower-case name for a `Debug` enum value, such as `text` for `SymbolKind::Text`.
fn word(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}").to_lowercase()
}

fn row(lua: &Lua, name: &str, address: u64, size: u64, kind: String) -> mlua::Result<Table> {
    let row = lua.create_table()?;
    row.set("name", name)?;
    row.set("address", address)?;
    row.set("size", size)?;
    row.set("kind", kind)?;
    Ok(row)
}

/// What a lookup of one function gave: its value, or `nil` and the reason.
fn found<T>(result: anyhow::Result<T>) -> (Option<T>, Option<String>) {
    match result {
        Ok(value) => (Some(value), None),
        Err(error) => (None, Some(format!("{error:#}"))),
    }
}

/// One relocation inside a function.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Reloc {
    /// Offset within the function.
    offset: u64,
    target: String,
    /// Normalised kind.
    kind: String,
    /// The format's type number.
    raw: u32,
    /// The explicit addend, or `None` where the field holds it.
    addend: Option<i64>,
}

/// The relocations inside `symbol`.
fn relocations(bytes: &[u8], symbol: &str) -> anyhow::Result<Vec<Reloc>> {
    let file = object::File::parse(bytes).context("in the object")?;
    let (_, section, start) = defined(&file, symbol)?;
    let end = start + u64::try_from(function(bytes, symbol)?.bytes.len())?;
    Ok(relocations_within(&file, &section, start..end))
}

/// A data symbol: its bytes and the relocations inside them.
struct Data {
    bytes: Vec<u8>,
    relocations: Vec<Reloc>,
}

/// The data symbol `symbol`, which the object defines outside a code section with a size.
fn data(bytes: &[u8], symbol: &str) -> anyhow::Result<Data> {
    let file = object::File::parse(bytes).context("in the object")?;
    let (found, section, start) = defined(&file, symbol)?;
    anyhow::ensure!(
        section.kind() != object::SectionKind::Text,
        "{symbol} is in a code section, not data"
    );
    anyhow::ensure!(
        section.kind() != object::SectionKind::UninitializedData,
        "{symbol} is in a section the object does not store"
    );
    anyhow::ensure!(found.size() > 0, "{symbol} has no size");
    let end = start + found.size();
    let content = section
        .data()?
        .get(usize::try_from(start)?..usize::try_from(end)?)
        .with_context(|| format!("{symbol} lies outside its section"))?
        .to_vec();
    Ok(Data {
        bytes: content,
        relocations: relocations_within(&file, &section, start..end),
    })
}

/// The relocations of `section` that lie in `span`, their offsets counted from its start.
fn relocations_within(
    file: &object::File<'_>,
    section: &object::Section<'_, '_>,
    span: std::ops::Range<u64>,
) -> Vec<Reloc> {
    let start = span.start;
    let mut found: Vec<_> = section
        .relocations()
        .filter(|(offset, _)| span.contains(offset))
        .map(|(offset, relocation)| {
            let target = match relocation.target() {
                object::RelocationTarget::Symbol(index) => file
                    .symbol_by_index(index)
                    .ok()
                    .and_then(|target| target.name().ok().map(str::to_owned)),
                object::RelocationTarget::Section(index) => file
                    .section_by_index(index)
                    .ok()
                    .and_then(|target| target.name().ok().map(str::to_owned)),
                _ => None,
            };
            let raw = match relocation.flags() {
                object::RelocationFlags::Coff { typ } => u32::from(typ.0),
                object::RelocationFlags::Elf { r_type } => r_type.0,
                object::RelocationFlags::MachO { r_type, .. } => u32::from(r_type.0),
                _ => 0,
            };
            Reloc {
                offset: offset - start,
                target: target.unwrap_or_default(),
                kind: word(&relocation.kind()),
                raw,
                addend: (!relocation.has_implicit_addend()).then(|| relocation.addend()),
            }
        })
        .collect();
    found.sort();
    found
}

/// The Lua list of `found`, one `{offset, target, kind, raw, addend}` row each.
fn relocation_rows(lua: &Lua, found: Vec<Reloc>) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for Reloc {
        offset,
        target,
        kind,
        raw,
        addend,
    } in found
    {
        let row = lua.create_table()?;
        row.set("offset", offset)?;
        row.set("target", target)?;
        row.set("kind", kind)?;
        row.set("raw", raw)?;
        row.set("addend", addend)?;
        list.push(row)?;
    }
    Ok(list)
}

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("symbols", |lua, this, ()| {
            let file = this.file()?;
            let list = lua.create_table()?;
            for symbol in file.symbols() {
                match symbol.name() {
                    Ok(name) if !name.is_empty() => list.push(row(
                        lua,
                        name,
                        symbol.address(),
                        symbol.size(),
                        word(&symbol.kind()),
                    )?)?,
                    _ => {}
                }
            }
            Ok(list)
        });
        methods.add_method("sections", |lua, this, ()| {
            let file = this.file()?;
            let list = lua.create_table()?;
            for section in file.sections() {
                list.push(row(
                    lua,
                    section.name().unwrap_or_default(),
                    section.address(),
                    section.size(),
                    word(&section.kind()),
                )?)?;
            }
            Ok(list)
        });
        methods.add_method("bytes", |lua, this, symbol: String| {
            let bytes = function(this.bytes(), &symbol).map(|found| found.bytes);
            match found(bytes) {
                (Some(bytes), _) => Ok((Some(lua.create_string(bytes)?), None)),
                (None, reason) => Ok((None, reason)),
            }
        });
        methods.add_method("relocations", |lua, this, symbol: String| {
            match found(relocations(this.bytes(), &symbol)) {
                (Some(found), _) => Ok((Some(relocation_rows(lua, found)?), None)),
                (None, reason) => Ok((None, reason)),
            }
        });
        methods.add_method("data", |lua, this, symbol: String| {
            match found(data(this.bytes(), &symbol)) {
                (Some(Data { bytes, relocations }), _) => {
                    let row = lua.create_table()?;
                    row.set("size", bytes.len())?;
                    row.set("bytes", lua.create_string(bytes)?)?;
                    row.set("relocations", relocation_rows(lua, relocations)?)?;
                    Ok((Some(row), None))
                }
                (None, reason) => Ok((None, reason)),
            }
        });
    }
}

/// The instruction set `target` names: a handle's object, or a name.
fn isa_of(target: &Value) -> mlua::Result<Isa> {
    match target {
        Value::UserData(data) => {
            let handle = data.borrow::<Handle>()?;
            Isa::of(&handle.file()?).ok_or_else(|| {
                mlua::Error::runtime("the object's architecture has no decoder".to_owned())
            })
        }
        Value::String(name) => {
            let name = name.to_str()?;
            Isa::named(&name)
                .ok_or_else(|| mlua::Error::runtime(format!("`{name}` is not an instruction set")))
        }
        _ => Err(mlua::Error::runtime(
            "decode takes a handle or an instruction set name".to_owned(),
        )),
    }
}

fn decode(lua: &Lua, (target, bytes): (Value, mlua::LuaString)) -> mlua::Result<Table> {
    let isa = isa_of(&target)?;
    let bytes = bytes.as_bytes();
    let lines = decode::lines(isa, &bytes);
    let described = if isa == (Isa::X86 { bitness: 32 }) {
        reprobit_check::describe(&bytes)
    } else {
        Vec::new()
    };
    let list = lua.create_table()?;
    for (index, line) in lines.into_iter().enumerate() {
        let row = lua.create_table()?;
        row.set("offset", line.offset)?;
        row.set("bytes", lua.create_string(&line.bytes)?)?;
        row.set("text", line.text)?;
        row.set("op", format!("{:016x}", line.op))?;
        row.set(
            "registers",
            line.registers
                .iter()
                .map(|register| format!("{register:016x}"))
                .collect::<Vec<_>>(),
        )?;
        row.set("immediate", line.immediate)?;
        // Both walk the same bytes with the same decoder, so they pair by index.
        if let Some(extra) = described
            .get(index)
            .filter(|extra| extra.offset == line.offset)
        {
            row.set("mnemonic", extra.mnemonic.as_str())?;
            row.set("form", extra.form.as_str())?;
            row.set("regs", extra.registers.clone())?;
            row.set("displacement", extra.displacement)?;
            row.set("flow", extra.flow)?;
        }
        list.push(row)?;
    }
    Ok(list)
}

/// A new handle when the checker accepts `args`, else `nil` and its reason.
fn rewrite(handle: &Handle, args: &[String]) -> (Option<Handle>, Option<String>) {
    let mut bytes = handle.bytes().to_vec();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = reprobit_check::rewrite(&mut bytes, &args).map(|()| Handle::new(bytes));
    found(result)
}

/// `instruction`, a row `rbit.decode` returned, re-encoded with its `registers` and `immediate`.
fn encode(
    lua: &Lua,
    (target, instruction): (Value, Table),
) -> mlua::Result<(Option<mlua::LuaString>, Option<String>)> {
    let isa = isa_of(&target)?;
    let bytes: mlua::LuaString = instruction.get("bytes")?;
    let registers: Vec<String> = instruction.get("registers")?;
    let immediate: Option<i64> = instruction.get("immediate")?;
    let registers = registers
        .iter()
        .map(|register| {
            u64::from_str_radix(register, 16).map_err(|error| {
                mlua::Error::runtime(format!("register `{register}` is not a key: {error}"))
            })
        })
        .collect::<mlua::Result<Vec<_>>>()?;
    match found(decode::encode::encode(
        isa,
        &bytes.as_bytes(),
        &registers,
        immediate,
    )) {
        (Some(encoded), _) => Ok((Some(lua.create_string(encoded)?), None)),
        (None, reason) => Ok((None, reason)),
    }
}

/// A copy of `handle` whose function `symbol` holds `patch` at `offset`, refused past the
/// function's end or over a field a relocation patches.
fn patch(handle: &Handle, symbol: &str, offset: usize, patch: &[u8]) -> anyhow::Result<Handle> {
    let (start, function) = locate(handle.bytes(), symbol)?;
    let end = offset
        .checked_add(patch.len())
        .filter(|&end| end <= function.bytes.len())
        .with_context(|| {
            format!(
                "{} bytes at {offset} run past the end of {symbol}, {} bytes long",
                patch.len(),
                function.bytes.len()
            )
        })?;
    if let Some(field) = function
        .relocated
        .iter()
        .find(|field| field.offset < end && offset < field.offset + field.clear.len())
    {
        anyhow::bail!(
            "bytes {offset}..{end} overlap the field a relocation patches at {}",
            field.offset
        );
    }
    let mut bytes = handle.bytes().to_vec();
    bytes[start + offset..start + end].copy_from_slice(patch);
    Ok(Handle::new(bytes))
}

/// Defines the global `rbit` in `lua`.
pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let rbit = lua.create_table()?;
    rbit.set("decode", lua.create_function(decode)?)?;
    rbit.set("encode", lua.create_function(encode)?)?;
    rbit.set(
        "patch",
        lua.create_function(
            |_,
             (handle, symbol, offset, bytes): (
                UserDataRef<Handle>,
                String,
                usize,
                mlua::LuaString,
            )| { Ok(found(patch(&handle, &symbol, offset, &bytes.as_bytes()))) },
        )?,
    )?;
    rbit.set(
        "rewrite",
        lua.create_function(|_, (handle, args): (UserDataRef<Handle>, Vec<String>)| {
            Ok(rewrite(&handle, &args))
        })?,
    )?;
    lua.globals().set("rbit", rbit)
}

#[cfg(test)]
mod tests;
