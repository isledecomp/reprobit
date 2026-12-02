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
//! - `rbit.rewrite(handle, args)` returns a new handle when the checker
//!   accepts the rewrite `args`, such as `{"schedule", "--symbol", "_f",
//!   "--order", "1,0,2"}`, or `nil, reason` when it refuses. It writes no file.
//! - `rbit.propose(built, reference, symbol)` returns the rewrite chains the
//!   checker's search finds that rebuild `reference`'s function from `built`'s,
//!   each a list of arguments, or `nil, reason`. A chain is a candidate only:
//!   the host certifies it before applying it.
//! - `handle:symbols()` lists `{name, address, size, kind}`, and
//!   `handle:sections()` lists `{name, address, size, kind}`.
//! - `handle:bytes(symbol)` returns the function's bytes as a string, and
//!   `handle:relocations(symbol)` lists its `{offset, target, kind, raw}`
//!   (`offset` within the function, `raw` the format's own type number); each
//!   is `nil, reason` for a symbol the object lacks.

use std::sync::Arc;

use anyhow::Context as _;
use mlua::{Lua, Table, UserData, UserDataMethods, UserDataRef, Value};
use object::{Object, ObjectSection, ObjectSymbol};

use crate::binary::{defined, function};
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

/// The relocations inside `symbol`: offset within the function, target name,
/// normalised kind and the format's type number.
fn relocations(bytes: &[u8], symbol: &str) -> anyhow::Result<Vec<(u64, String, String, u32)>> {
    let file = object::File::parse(bytes).context("in the object")?;
    let (_, section, start) = defined(&file, symbol)?;
    let end = start + u64::try_from(function(bytes, symbol)?.bytes.len())?;
    let mut found: Vec<_> = section
        .relocations()
        .filter(|(offset, _)| (start..end).contains(offset))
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
            (
                offset - start,
                target.unwrap_or_default(),
                word(&relocation.kind()),
                raw,
            )
        })
        .collect();
    found.sort();
    Ok(found)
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
                (Some(found), _) => {
                    let list = lua.create_table()?;
                    for (offset, target, kind, raw) in found {
                        let row = lua.create_table()?;
                        row.set("offset", offset)?;
                        row.set("target", target)?;
                        row.set("kind", kind)?;
                        row.set("raw", raw)?;
                        list.push(row)?;
                    }
                    Ok((Some(list), None))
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

/// Defines the global `rbit` in `lua`.
pub(super) fn install(lua: &Lua) -> mlua::Result<()> {
    let rbit = lua.create_table()?;
    rbit.set("decode", lua.create_function(decode)?)?;
    rbit.set(
        "rewrite",
        lua.create_function(|_, (handle, args): (UserDataRef<Handle>, Vec<String>)| {
            Ok(rewrite(&handle, &args))
        })?,
    )?;
    rbit.set(
        "propose",
        lua.create_function(
            |_, (built, reference, symbol): (UserDataRef<Handle>, UserDataRef<Handle>, String)| {
                Ok(found(reprobit_check::propose(
                    built.bytes(),
                    reference.bytes(),
                    &symbol,
                )))
            },
        )?,
    )?;
    lua.globals().set("rbit", rbit)
}

#[cfg(test)]
mod tests;
