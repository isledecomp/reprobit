//! `rbit demangle`: the class, method, parameters and flags a symbol's mangling spells out.

use std::fmt::Write as _;

use anyhow::Result;

use super::{Outcome, done};
use crate::demangle::{self, Reading};

pub(super) fn demangle(symbols: &[String]) -> Result<Outcome> {
    let read: Vec<Reading> = symbols
        .iter()
        .map(|symbol| demangle::demangle(symbol))
        .collect();
    let mut text = String::new();
    for item in &read {
        match (&item.scheme, &item.demangled) {
            (Some(scheme), Some(name)) => writeln!(text, "{}: {name} [{scheme}]", item.symbol)?,
            _ => writeln!(text, "{}: not mangled", item.symbol)?,
        }
    }
    Ok(done(
        serde_json::to_value(&read)?,
        text.trim_end().to_owned(),
    ))
}
