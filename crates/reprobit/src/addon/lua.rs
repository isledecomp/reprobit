//! The in-process add-on path: Lua proposes, Rust certifies. A script's
//! `propose(built, reference, symbol)` returns argument lists, each a rewrite
//! or a chain of rewrites in the checker's syntax. `rbit` runs each through the Rust
//! checker for its kind (`reprobit_check::rewrite`) and applies only the ones
//! it accepts; a refused one is reported with the checker's reason and never
//! applied. A script cannot grade its own work: of what it returns, only each
//! proposal's strings are read, and whether `built` is equivalent to
//! `reference` is decided by `reprobit_check::equivalent` alone.

use std::collections::BTreeMap;
use std::sync::Arc;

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

/// What a `verdict` or `score` hook is asked about one graded function.
pub(crate) struct HookInput {
    pub(crate) symbol: String,
    /// `exact` or `reloc` for a verdict hook, `different` for a score hook.
    pub(crate) grade: &'static str,
    /// The engine's own distance, where the architecture is one `decode` reads.
    pub(crate) distance: Option<u64>,
    pub(crate) built: Handle,
    /// The reference object, for a step with a `reference-object`.
    pub(crate) reference: Option<Handle>,
    /// The reference function's bytes, carved from the binary for a `reference-binary` step.
    pub(crate) reference_bytes: Vec<u8>,
    /// Where the reference bytes were carved, for a `reference-binary` step.
    pub(crate) address: Option<u64>,
    /// The step's symbol map as name to address, for a `reference-binary` step.
    pub(crate) addresses: Option<Arc<BTreeMap<String, u64>>>,
}

impl IntoLua for HookInput {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let input = lua.create_table()?;
        input.set("symbol", self.symbol)?;
        input.set("grade", self.grade)?;
        input.set("distance", self.distance)?;
        input.set("built", self.built)?;
        input.set("reference", self.reference)?;
        input.set("reference_bytes", lua.create_string(self.reference_bytes)?)?;
        input.set("address", self.address)?;
        if let Some(addresses) = self.addresses {
            let lookup =
                lua.create_function(move |_, name: String| Ok(addresses.get(&name).copied()))?;
            input.set("symbol_address", lookup)?;
        }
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
pub(crate) fn verdict(script: &Script, input: HookInput) -> Result<Option<String>> {
    let Reason(reason) = script.call_as("verdict", input)?;
    Ok(reason)
}

/// What `score` returned: a distance, as a non-negative whole number.
struct Distance(u64);

/// The largest whole number a Lua number holds exactly.
const EXACT: f64 = 9_007_199_254_740_992.0;

impl FromLua for Distance {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        let wrong = |what: String| {
            mlua::Error::runtime(format!("score returned {what}, not a non-negative integer"))
        };
        match value {
            Value::Integer(number) => u64::try_from(number)
                .map(Self)
                .map_err(|_| wrong(number.to_string())),
            // Luau has one number type, so a whole float counts as an integer.
            Value::Number(number) if number.fract() == 0.0 && (0.0..EXACT).contains(&number) =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "checked whole and in range"
                )]
                Ok(Self(number as u64))
            }
            Value::Number(number) => Err(wrong(number.to_string())),
            other => Err(wrong(other.type_name().to_owned())),
        }
    }
}

/// Calls `script`'s `score` and returns the distance it gives.
///
/// # Errors
///
/// When the script fails or stops, or returns anything but a non-negative integer.
pub(crate) fn score(script: &Script, input: HookInput) -> Result<u64> {
    let Distance(distance) = script.call_as("score", input)?;
    Ok(distance)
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
