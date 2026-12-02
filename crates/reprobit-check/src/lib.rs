//! `ReproBit`'s checkers for i386 COFF objects from MSVC 4.x. Each rewrite
//! changes what a newer source cannot steer the old compiler to, and applies
//! only when its checker accepts it: `schedule` reorders a function's
//! instructions to a declared order that keeps every dependence, `rename`
//! renames registers in chosen instructions where every value still reaches
//! the same uses, `exchange` swaps operands where the old compiler picked the
//! other of two equal forms, and `region` reorders and renames a straight run
//! at once, proved by simulating both runs. [`equivalent`] validates a build
//! against its reference where their bytes cannot agree. The Lean proofs in
//! `proofs/` replay the verdicts of `schedule`, `correspond` and `rename`.

#[cfg(test)]
mod cases;
mod coff;
mod correspond;
mod describe;
mod equivalent;
mod exchange;
mod layout;
mod region;
mod rename;
mod reorder;
mod schedule;
mod search;

use anyhow::{Context as _, Result, bail};

use crate::coff::Coff;
pub use crate::describe::{Described, describe};

/// How each rewrite is spelled: `<name> --symbol <symbol> <flag> <value>`.
pub const REWRITES: &str = "schedule --symbol <name> --order <i,j,…>, rename --symbol <name> --map <i:from:to,…>, exchange --symbol <name> --at <i[:fields],…>, or region --symbol <name> --rewrite <i,j,…[/i:from:to,…]>";

/// Applies one rewrite, `<name> --symbol <symbol> <flag> <value>`, to the
/// object in `bytes`, once its checker accepts it.
///
/// # Errors
///
/// When the rewrite is not one of [`REWRITES`], the object or symbol cannot
/// be read, or the checker refuses the rewrite, with its reason.
pub fn rewrite(bytes: &mut Vec<u8>, rewrite: &[&str]) -> Result<()> {
    let [name, "--symbol", symbol, flag, value] = rewrite else {
        bail!("a rewrite is {REWRITES}");
    };
    let function = Coff::parse(bytes)?.function(symbol)?;
    let code = match (*name, *flag) {
        ("schedule", "--order") => {
            let order = value
                .split(',')
                .map(|item| {
                    item.trim()
                        .parse::<usize>()
                        .with_context(|| format!("{item} is not an instruction index"))
                })
                .collect::<Result<Vec<_>>>()?;
            return reorder::reorder(bytes, symbol, &order);
        }
        ("rename", "--map") => {
            *bytes = rename::apply(bytes, &function, &rename::parse(value)?)?;
            return Ok(());
        }
        ("region", "--rewrite") => {
            *bytes = region::apply(bytes, &function, &region::parse(value)?)?;
            return Ok(());
        }
        ("exchange", "--at") => exchange::apply(&function, &exchange::parse(value)?)?,
        _ => bail!("a rewrite is {REWRITES}"),
    };
    bytes[function.file..function.file + code.len()].copy_from_slice(&code);
    Ok(())
}

/// The chains of rewrites, each as its arguments, that turn `symbol` in the
/// object `built` into the one in `reference`; none when they already agree.
///
/// # Errors
///
/// When either object or its `symbol` cannot be read.
pub fn propose(built: &[u8], reference: &[u8], symbol: &str) -> Result<Vec<Vec<String>>> {
    let wanted = Coff::parse(reference)?.function(symbol)?.bytes;
    if Coff::parse(built)?.function(symbol)?.bytes == wanted {
        return Ok(Vec::new());
    }
    search::search(built, reference, symbol, search::CHAIN)
}

/// Whether `symbol` in the object `built` behaves as the one in `reference`:
/// `None` when the translation validator accepts the pair, or the reason it
/// refuses it.
///
/// # Errors
///
/// When either object or its `symbol` cannot be read; a refusal is not an error.
pub fn equivalent(built: &[u8], reference: &[u8], symbol: &str) -> Result<Option<String>> {
    let ours = Coff::parse(built)?.function(symbol)?;
    let theirs = Coff::parse(reference)?.function(symbol)?;
    Ok(equivalent::check(&ours, &theirs)
        .err()
        .map(|error| format!("{error:#}")))
}
