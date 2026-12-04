//! The source hook: before a compile step builds, each add-on the project lists under
//! `hooks.source` is shown the step's source and may override the step's compiler, its
//! arguments and its environment. The engine applies the overrides and validates them; the
//! add-on holds every compiler or platform fact, such as a `// FLAGS:` line.

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result, ensure};
use mlua::{FromLua, IntoLua, Lua, Value};

use super::Addon;
use crate::catalog::Catalog;
use crate::project::{Loaded, Step};
use crate::script::Script;

/// What a source hook is asked about the step it may override.
struct SourceInput {
    /// The source's project-relative path.
    path: String,
    bytes: Vec<u8>,
    /// The id of the step's compiler.
    compiler: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl IntoLua for SourceInput {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let input = lua.create_table()?;
        input.set("path", self.path)?;
        input.set("bytes", lua.create_string(self.bytes)?)?;
        input.set("compiler", self.compiler)?;
        input.set("args", self.args)?;
        input.set("env", self.env)?;
        Ok(Value::Table(input))
    }
}

/// What `source` returned; each field that is `None` leaves the step's own as it is.
#[derive(Default)]
struct Overrides {
    compiler: Option<String>,
    args: Option<Vec<String>>,
    append_args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl FromLua for Overrides {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        let table = match value {
            Value::Nil => return Ok(Self::default()),
            Value::Table(table) => table,
            other => {
                return Err(mlua::Error::runtime(format!(
                    "source returned {}, not nil or a table",
                    other.type_name()
                )));
            }
        };
        let mut overrides = Self::default();
        for pair in table.pairs::<String, Value>() {
            let (key, value) = pair?;
            match key.as_str() {
                "compiler" => overrides.compiler = Some(String::from_lua(value, lua)?),
                "args" => overrides.args = Some(Vec::from_lua(value, lua)?),
                "append_args" => overrides.append_args = Vec::from_lua(value, lua)?,
                "env" => overrides.env = BTreeMap::from_lua(value, lua)?,
                other => {
                    return Err(mlua::Error::runtime(format!(
                        "source returned the key `{other}`, which is not compiler, args, append_args or env"
                    )));
                }
            }
        }
        Ok(overrides)
    }
}

/// A step's program, arguments and environment once the source hooks have run.
pub(crate) struct Resolved {
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: BTreeMap<String, String>,
    /// Each hook's id and content digest, for the cache key and the receipt.
    pub(crate) hooks: Vec<(String, String)>,
}

/// The project's loaded source add-ons.
pub(crate) struct Hooks {
    hooks: Vec<(String, String, Script)>,
}

/// Splits a step's `program` into the id of the tool it names and the command, as the build
/// reads it: `id:command`, where a drive path such as `C:\x` is no id.
fn split(program: &str) -> (Option<&str>, &str) {
    match program.split_once(':') {
        Some((id, name)) if !id.is_empty() && !name.starts_with('\\') => (Some(id), name),
        _ => (None, program),
    }
}

impl Hooks {
    /// Loads each add-on `hooks.source` lists; none when it lists none.
    ///
    /// # Errors
    ///
    /// When a listed add-on is not installed, is not of kind `addon`, differs from its pin,
    /// or its script fails to load.
    pub(crate) fn open(catalog: &Catalog, loaded: &Loaded) -> Result<Self> {
        let hooks = loaded
            .project
            .hooks
            .source
            .iter()
            .map(|id| {
                let addon = Addon::open(catalog, loaded, id)?;
                let script = addon.script().with_context(|| format!("add-on {id}"))?;
                Ok((id.clone(), addon.tree, script))
            })
            .collect::<Result<_>>()?;
        Ok(Self { hooks })
    }

    /// The step's program, arguments and environment after each hook ran in order, each
    /// seeing the result of the one before.
    ///
    /// # Errors
    ///
    /// When the source cannot be read, a hook fails or stops at a limit, or returns a key or
    /// value the engine does not define, or a compiler outside `toolchain.tools`, naming
    /// the add-on.
    pub(crate) fn apply(&self, loaded: &Loaded, step: &Step) -> Result<Resolved> {
        let mut resolved = Resolved {
            program: step.program.clone(),
            args: step.args.clone(),
            env: step.env.clone(),
            hooks: self
                .hooks
                .iter()
                .map(|(id, tree, _)| (id.clone(), tree.clone()))
                .collect(),
        };
        let Some(input) = step
            .inputs
            .iter()
            .find_map(|input| input.strip_prefix("source/"))
            .filter(|_| !self.hooks.is_empty())
        else {
            return Ok(resolved);
        };
        let bytes = fs::read(loaded.root.join(input))
            .with_context(|| format!("step {} source {input}", step.id))?;
        let toolchain = &loaded.project.toolchain;
        for (id, _, script) in &self.hooks {
            let (named, command) = split(&resolved.program);
            let compiler = named.unwrap_or(&toolchain.compiler).to_owned();
            let command = command.to_owned();
            let asked = SourceInput {
                path: input.to_owned(),
                bytes: bytes.clone(),
                compiler: compiler.clone(),
                args: resolved.args.clone(),
                env: resolved.env.clone(),
            };
            let Overrides {
                compiler: chosen,
                args,
                append_args,
                env,
            } = script
                .call_as("source", asked)
                .with_context(|| format!("add-on {id}, for step {}", step.id))?;
            if let Some(chosen) = chosen.filter(|chosen| *chosen != compiler) {
                ensure!(
                    chosen == toolchain.compiler || toolchain.tools.contains(&chosen),
                    "add-on {id} chose the compiler {chosen}, which is not in toolchain.tools"
                );
                resolved.program = if chosen == toolchain.compiler {
                    command
                } else {
                    format!("{chosen}:{command}")
                };
            }
            if let Some(args) = args {
                resolved.args = args;
            }
            resolved.args.extend(append_args);
            resolved.env.extend(env);
        }
        Ok(resolved)
    }
}
