//! The in-process add-on path: Lua proposes, Rust certifies. A script's
//! `propose(built, reference, symbol)` returns argument lists, each a rewrite
//! or a chain of rewrites in the checker's syntax. `rbit` runs each through the Rust
//! checker for its kind (`reprobit_check::rewrite`) and applies only the ones
//! it accepts; a refused one is reported with the checker's reason and never
//! applied. A script cannot grade its own work: of what it returns, only each
//! proposal's strings are read, and whether `built` is equivalent to
//! `reference` is decided by `reprobit_check::equivalent` alone.

use anyhow::Result;
use mlua::{FromLua, IntoLua, Lua, Value};

use crate::script::Script;
use crate::script::api::Handle;

/// A proposal the checker accepted, with the object it makes.
#[derive(Debug)]
pub(crate) struct Applied {
    pub(crate) args: Vec<String>,
    /// A copy of the built object with the rewrite applied.
    pub(crate) object: Vec<u8>,
}

/// A proposal the checker refused.
#[derive(Debug)]
pub(crate) struct Refused {
    pub(crate) args: Vec<String>,
    /// The checker's reason.
    pub(crate) reason: String,
}

/// What `reprobit_check::equivalent` says of the built function and the reference.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Equivalent,
    /// The validator's reason for refusing the pair.
    Differs(String),
}

/// What a script's proposals came to.
#[derive(Debug)]
pub(crate) struct Report {
    pub(crate) applied: Vec<Applied>,
    pub(crate) refused: Vec<Refused>,
    /// Whether the unrewritten built function is equivalent to the reference.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only the tests read it, to show a script cannot set it; `rbit verify` asks `Addon::equivalent`"
        )
    )]
    pub(crate) verdict: Verdict,
}

/// The argument lists a script returned. Each proposal is the sequence part of
/// its table, so an extra field such as `equivalent = true` is never read.
struct Proposals(Vec<Vec<String>>);

impl FromLua for Proposals {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match value {
            Value::Nil => Ok(Self(Vec::new())),
            Value::Table(list) => list
                .sequence_values::<mlua::Table>()
                .map(|entry| entry?.sequence_values::<String>().collect())
                .collect::<mlua::Result<_>>()
                .map(Self),
            other => Err(mlua::Error::runtime(format!(
                "propose returned {}, not a list of argument lists",
                other.type_name()
            ))),
        }
    }
}

/// What a verdict hook is asked about one function the engine graded a match.
pub(crate) struct VerdictInput {
    pub(crate) symbol: String,
    /// `exact` or `reloc`.
    pub(crate) grade: &'static str,
    pub(crate) built: Handle,
    /// The reference object, for a step with a `reference-object`.
    pub(crate) reference: Option<Handle>,
    /// The reference function's bytes, carved from the binary for a `reference-binary` step.
    pub(crate) reference_bytes: Vec<u8>,
    /// Where the reference bytes were carved, for a `reference-binary` step.
    pub(crate) address: Option<u64>,
}

impl IntoLua for VerdictInput {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let input = lua.create_table()?;
        input.set("symbol", self.symbol)?;
        input.set("grade", self.grade)?;
        input.set("built", self.built)?;
        input.set("reference", self.reference)?;
        input.set("reference_bytes", lua.create_string(self.reference_bytes)?)?;
        input.set("address", self.address)?;
        Ok(Value::Table(input))
    }
}

/// What `verdict` returned: `nil` to agree, or the reason to demote.
struct Reason(Option<String>);

impl FromLua for Reason {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match value {
            Value::Nil => Ok(Self(None)),
            Value::String(reason) => Ok(Self(Some(reason.to_string_lossy()))),
            other => Err(mlua::Error::runtime(format!(
                "verdict returned {}, not nil or a string reason",
                other.type_name()
            ))),
        }
    }
}

/// Calls `script`'s `verdict` and returns its reason to demote, if it gives one.
///
/// # Errors
///
/// When the script fails or stops, or returns something but `nil` or a string.
pub(crate) fn verdict(script: &Script, input: VerdictInput) -> Result<Option<String>> {
    let Reason(reason) = script.call_as("verdict", input)?;
    Ok(reason)
}

/// Words in one rewrite: `<name> --symbol <symbol> <flag> <value>`.
const REWRITE_WORDS: usize = 5;

/// `built` with every rewrite of `args` applied in order, a chain being several
/// rewrites in a row. Nothing is returned unless the checker accepts each.
pub(super) fn apply(built: &[u8], args: &[String]) -> Result<Vec<u8>> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut object = built.to_vec();
    // A length that is not a whole number of rewrites goes to the checker as one
    // piece, so that it names what a rewrite is.
    let chunk = if words.len().is_multiple_of(REWRITE_WORDS) && !words.is_empty() {
        REWRITE_WORDS
    } else {
        words.len().max(1)
    };
    for rewrite in words.chunks(chunk) {
        reprobit_check::rewrite(&mut object, rewrite)?;
    }
    Ok(object)
}

/// Calls `script`'s `propose` for `symbol` and checks what it proposes.
///
/// # Errors
///
/// When the script fails or stops, returns something other than a list of
/// argument lists, or an object or `symbol` cannot be read. A refused proposal
/// is not an error; it is in [`Report::refused`].
pub(crate) fn propose(
    script: &Script,
    built: &[u8],
    reference: &[u8],
    symbol: &str,
) -> Result<Report> {
    let Proposals(proposals) = script.call_as(
        "propose",
        (
            Handle::new(built.to_vec()),
            Handle::new(reference.to_vec()),
            symbol,
        ),
    )?;
    let mut applied = Vec::new();
    let mut refused = Vec::new();
    for args in proposals {
        match apply(built, &args) {
            Ok(object) => applied.push(Applied { args, object }),
            Err(error) => refused.push(Refused {
                args,
                reason: format!("{error:#}"),
            }),
        }
    }
    let verdict = match reprobit_check::equivalent(built, reference, symbol)? {
        None => Verdict::Equivalent,
        Some(reason) => Verdict::Differs(reason),
    };
    Ok(Report {
        applied,
        refused,
        verdict,
    })
}

#[cfg(test)]
mod tests;
