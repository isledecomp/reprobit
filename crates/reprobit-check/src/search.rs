//! Searching for the chain of rewrites that turns a built function into the
//! reference one.

use anyhow::Result;

use crate::coff::Coff;
use crate::reorder::propose;
use crate::{exchange, region, rename, rewrite};

/// How many rewrites a proposal chains at most.
pub(crate) const CHAIN: usize = 3;

/// The chains of at most `depth` rewrites that turn `symbol` in `built`
/// into the one in `reference`. Each rewrite but the last may leave the
/// registers apart, for a later one to rename.
pub(crate) fn search(
    built: &[u8],
    reference: &[u8],
    symbol: &str,
    depth: usize,
) -> Result<Vec<Vec<String>>> {
    let exact = derive(built, reference, symbol, false)?;
    if !exact.is_empty() || depth <= 1 {
        return Ok(exact);
    }
    let mut chains = Vec::new();
    for first in derive(built, reference, symbol, true)? {
        let mut bytes = built.to_vec();
        let args: Vec<&str> = first.iter().map(String::as_str).collect();
        if rewrite(&mut bytes, &args).is_err() {
            continue;
        }
        for rest in search(&bytes, reference, symbol, depth - 1)? {
            chains.push([first.clone(), rest].concat());
        }
    }
    Ok(chains)
}

/// The single rewrites that turn `symbol` in `built` into the one in
/// `reference`, or, when `loose`, into one with the same instruction forms.
fn derive(built: &[u8], reference: &[u8], symbol: &str, loose: bool) -> Result<Vec<Vec<String>>> {
    let (ours, theirs) = (
        Coff::parse(built)?.function(symbol)?,
        Coff::parse(reference)?.function(symbol)?,
    );
    let order = propose(&ours, &theirs, loose)?.map(|order| {
        let order: Vec<String> = order.iter().map(ToString::to_string).collect();
        ("schedule", "--order", order.join(","))
    });
    let map = (!loose)
        .then(|| rename::derive(built, symbol, &ours, &theirs.bytes))
        .flatten()
        .map(|map| ("rename", "--map", rename::format(&map)));
    let sites = exchange::derive(&ours, &theirs.bytes, loose)
        .map(|sites| ("exchange", "--at", exchange::format(&sites)));
    let mut found: Vec<_> = order.into_iter().chain(map).chain(sites).collect();
    if found.is_empty() && !loose {
        found.extend(
            region::derive(built, symbol, &ours, &theirs.bytes)
                .map(|region| ("region", "--rewrite", region::format(&region))),
        );
    }
    Ok(found
        .into_iter()
        .map(|(rewrite, flag, value)| {
            [rewrite, "--symbol", symbol, flag, &value]
                .map(str::to_owned)
                .to_vec()
        })
        .collect())
}
