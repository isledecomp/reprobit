//! The symbols hook: the add-on `hooks.symbols` names reads a step's symbol map in place of
//! the built-in splat reader. It is handed the map file's path and bytes and returns a list of
//! `{name, address, size?, kind?}`; the engine validates the list before it uses any of it, so
//! a malformed one is refused rather than half read, and the add-on is named in the error.

use anyhow::{Context, Result};
use mlua::{FromLua, IntoLua, Lua, Table, Value};

use super::Addon;
use crate::catalog::Catalog;
use crate::project::Loaded;
use crate::score::carve::{Place, SymbolMap};

/// What a symbols hook is asked: the map file as the step names it, and its content.
struct MapFile {
    path: String,
    bytes: Vec<u8>,
}

impl IntoLua for MapFile {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let input = lua.create_table()?;
        input.set("path", self.path)?;
        input.set("bytes", lua.create_string(self.bytes)?)?;
        Ok(Value::Table(input))
    }
}

/// The list a symbols hook returned, once every entry is valid.
struct Listing(SymbolMap);

impl FromLua for Listing {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        let Value::Table(list) = value else {
            return Err(refusal(format!(
                "symbols returned {}, not a list of entries",
                value.type_name()
            )));
        };
        let mut map = SymbolMap::new();
        for (index, entry) in list.sequence_values::<Value>().enumerate() {
            let at = index + 1;
            let Value::Table(entry) = entry? else {
                return Err(refusal(format!("entry {at} is not a table")));
            };
            let (name, place) = place(&entry, at)?;
            if let Some(before) = map.insert(name.clone(), place)
                && before.address != place.address
            {
                return Err(refusal(format!(
                    "entry {at} names {name} at {:#x}, but it is at {:#x} too",
                    place.address, before.address
                )));
            }
        }
        Ok(Self(map))
    }
}

fn refusal(message: String) -> mlua::Error {
    mlua::Error::runtime(message)
}

/// The name and place one entry gives.
fn place(entry: &Table, at: usize) -> mlua::Result<(String, Place)> {
    let name = match entry.get::<Value>("name")? {
        Value::String(name) if !name.as_bytes().is_empty() => name.to_string_lossy(),
        _ => {
            return Err(refusal(format!(
                "entry {at} has no name, or one that is not a non-empty string"
            )));
        }
    };
    let address = whole(&entry.get("address")?).ok_or_else(|| {
        refusal(format!(
            "entry {at} ({name}) has an address that is not a non-negative integer"
        ))
    })?;
    let size = match entry.get::<Value>("size")? {
        Value::Nil => None,
        value => Some(whole(&value).ok_or_else(|| {
            refusal(format!(
                "entry {at} ({name}) has a size that is not a non-negative integer"
            ))
        })?),
    };
    match entry.get::<Value>("kind")? {
        Value::Nil | Value::String(_) => {}
        _ => {
            return Err(refusal(format!(
                "entry {at} ({name}) has a kind that is not a string"
            )));
        }
    }
    Ok((name, Place { address, size }))
}

/// A non-negative integer; a float or a string is not one, even where it reads as a number.
fn whole(value: &Value) -> Option<u64> {
    match value {
        Value::Integer(number) => u64::try_from(*number).ok(),
        _ => None,
    }
}

/// The symbol map in `bytes`, the content of the file at `path`, as the add-on `id` reads it.
///
/// # Errors
///
/// When the add-on is not listed, installed or of kind `addon`, fails its pin, errors or stops
/// at a limit, or returns a list that is malformed; each error names the add-on.
pub(crate) fn read_map(loaded: &Loaded, id: &str, path: &str, bytes: Vec<u8>) -> Result<SymbolMap> {
    let catalog = Catalog::load()?;
    let script = Addon::open(&catalog, loaded, id)?.script();
    let script = script.with_context(|| format!("add-on {id}"))?;
    let Listing(map) = script
        .call_as(
            "symbols",
            MapFile {
                path: path.to_owned(),
                bytes,
            },
        )
        .with_context(|| format!("add-on {id}"))?;
    Ok(map)
}
