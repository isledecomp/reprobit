//! The variants hook: each add-on the project lists under `hooks.variants` proposes
//! rewrites of a function's source, which `rbit variants` compiles and scores. The
//! hook knows no compiler: which spellings win is the add-on's knowledge. A script
//! only proposes text; whether a rewrite matches is decided by compiling it.

use anyhow::{Context, Result};
use mlua::{FromLua, IntoLua, Lua, Value};

use super::Addon;
use crate::catalog::Catalog;
use crate::project::Loaded;
use crate::script::Script;

/// One rewrite an add-on proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Variant {
    /// The add-on's label for the rewrite, such as the rule that made it.
    pub(crate) name: String,
    /// The whole source text with the rewrite made; bytes, as a source need not be UTF-8.
    pub(crate) source: Vec<u8>,
}

/// Source text handed to a script as a Lua string, which holds any bytes.
struct Text<'a>(&'a [u8]);

impl IntoLua for Text<'_> {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(Value::String(lua.create_string(self.0)?))
    }
}

/// What `variants` returned: only each entry's `name` and `source` are read.
struct Proposals(Vec<Variant>);

impl FromLua for Proposals {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        let list = match value {
            Value::Nil => return Ok(Self(Vec::new())),
            Value::Table(list) => list,
            other => {
                return Err(mlua::Error::runtime(format!(
                    "variants returned {}, not a list of {{ name, source }} tables",
                    other.type_name()
                )));
            }
        };
        let mut proposals = Vec::new();
        for entry in list.sequence_values::<mlua::Table>() {
            let entry = entry?;
            let name: mlua::LuaString = entry.get("name")?;
            let source: mlua::LuaString = entry.get("source")?;
            proposals.push(Variant {
                name: name.to_string_lossy(),
                source: source.as_bytes().to_vec(),
            });
        }
        Ok(Self(proposals))
    }
}

/// The project's loaded variants add-ons, which `rbit variants` asks once per round.
pub(crate) struct Proposer {
    hooks: Vec<(String, Script)>,
}

impl Proposer {
    /// Loads each add-on `hooks.variants` lists.
    ///
    /// # Errors
    ///
    /// When the project lists none, or a listed add-on is not installed, is not of kind
    /// `addon`, differs from its pin, or its script fails to load.
    pub(crate) fn open(loaded: &Loaded) -> Result<Self> {
        let ids = &loaded.project.hooks.variants;
        if ids.is_empty() {
            return Err(crate::failure::Usage(
                "the project lists no add-on under hooks.variants; add one to toolchain.tools \
                 and to [hooks] variants, such as mwcc-search for mwcc"
                    .to_owned(),
            )
            .into());
        }
        let catalog = Catalog::load()?;
        let hooks = ids
            .iter()
            .map(|id| {
                let script = Addon::open(&catalog, loaded, id)?.script();
                Ok((id.clone(), script.with_context(|| format!("add-on {id}"))?))
            })
            .collect::<Result<_>>()?;
        Ok(Self { hooks })
    }

    /// The rewrites each add-on proposes for `symbol` in `source`, in hook order and then
    /// in each add-on's own order.
    ///
    /// # Errors
    ///
    /// When a script fails, stops at a limit, or returns something but a list of
    /// `{ name, source }` tables, naming the add-on.
    pub(crate) fn propose(&self, source: &[u8], symbol: &str) -> Result<Vec<Variant>> {
        let mut all = Vec::new();
        for (id, script) in &self.hooks {
            let Proposals(found) = script
                .call_as("variants", (Text(source), symbol))
                .with_context(|| format!("add-on {id}"))?;
            all.extend(found);
        }
        Ok(all)
    }
}
