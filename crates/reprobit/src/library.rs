//! `rbit locate`: finds where each function of a library's objects sits in a linked
//! binary. Library code is verified against its original objects rather than decompiled,
//! so a function counts only when its bytes appear at one place, with every field the
//! linker patches left out of the comparison.

use anyhow::{Context, Result};
use object::read::archive::ArchiveFile;
use object::{Object, ObjectSection, ObjectSymbol, SectionKind, SymbolKind};
use serde::Serialize;
use std::collections::BTreeMap;

use crate::binary::{self, Span};

/// Where one library function was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    /// At exactly one place.
    Found,
    /// At more than one place, so the bytes do not say which copy is the library's.
    Ambiguous,
    /// Nowhere.
    Absent,
}

/// One library function's result.
#[derive(Debug, Serialize)]
pub(crate) struct Placed {
    pub(crate) name: String,
    /// The name as the language writes it, when the symbol is mangled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) demangled: Option<String>,
    pub(crate) status: Status,
    pub(crate) size: usize,
    /// The binary's address of the function, when `found`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) address: Option<u64>,
    /// How many places hold the bytes, when `ambiguous`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) places: Option<usize>,
    /// `member:function` of each other function found at the same place.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) shared: Vec<String>,
}

/// One object's results.
#[derive(Debug, Serialize)]
pub(crate) struct Member {
    /// The archive member's name, or the object's file name.
    #[serde(rename = "member")]
    pub(crate) name: String,
    /// Every function the object defines is `found`.
    pub(crate) linked: bool,
    /// Some functions `found`, none `ambiguous`, every other one absent from the binary:
    /// a linker dropped the unused ones. Never with `linked`.
    #[serde(skip_serializing_if = "is_false")]
    pub(crate) stripped: bool,
    pub(crate) functions: Vec<Placed>,
    /// Absent functions left out of `functions`, without `--all`.
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) absent: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
const fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
const fn is_false(flag: &bool) -> bool {
    !*flag
}

/// Every object's results and the totals.
#[derive(Debug, Serialize)]
pub(crate) struct Summary {
    pub(crate) members: Vec<Member>,
    pub(crate) linked: usize,
    /// Members that are `stripped`.
    pub(crate) stripped: usize,
    pub(crate) found: usize,
    pub(crate) found_bytes: usize,
    /// Members left out of `members` because none of their functions was placed.
    pub(crate) unplaced: usize,
}

/// The objects in `bytes`: each member of an `ar` archive, or the object itself.
pub(crate) fn objects(name: &str, bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    if !bytes.starts_with(b"!<arch>\n") {
        return Ok(vec![(name.to_owned(), bytes.to_vec())]);
    }
    let archive = ArchiveFile::parse(bytes).with_context(|| format!("cannot read {name}"))?;
    archive
        .members()
        .map(|member| {
            let member = member?;
            Ok((
                String::from_utf8_lossy(member.name()).into_owned(),
                member.data(bytes)?.to_vec(),
            ))
        })
        .collect()
}

/// Finds the function `name` of the object `bytes` in `code`, or `None` for one that is
/// empty or cannot be read out.
fn search(code: &[(u64, &[u8])], bytes: &[u8], name: String) -> Option<(Placed, Trace)> {
    let function = binary::function(bytes, &name).ok()?;
    if function.bytes.is_empty() {
        return None;
    }
    let (section, offset) = binary::placement(bytes, &name).ok()?;
    let mut kept = vec![0xff_u8; function.bytes.len()];
    for field in &function.relocated {
        for (keep, clear) in kept.iter_mut().skip(field.offset).zip(&field.clear) {
            *keep &= !clear;
        }
    }
    let at = places(code, &function.bytes, &kept);
    let status = match at.len() {
        0 => Status::Absent,
        1 => Status::Found,
        _ => Status::Ambiguous,
    };
    let placed = Placed {
        demangled: crate::demangle::readable(&name),
        size: function.bytes.len(),
        address: at.first().copied().filter(|_| at.len() == 1),
        places: (at.len() > 1).then_some(at.len()),
        shared: Vec::new(),
        status,
        name,
    };
    let print = function
        .bytes
        .iter()
        .zip(&kept)
        .map(|(byte, keep)| (*keep != 0).then_some(byte & keep))
        .collect();
    let trace = Trace {
        at,
        section,
        offset,
        print,
    };
    Some((placed, trace))
}

/// Finds each function of `objects` in the code sections of `binary`. A member that is
/// not an object, such as an import stub, or defines no function, is left out. Unless
/// `all`, so is a member with nothing `found` or `ambiguous`: a vendor archive holds
/// hundreds of objects a binary never links, and listing them buries the ones it does.
pub(crate) fn locate(binary: &[u8], objects: &[(String, Vec<u8>)], all: bool) -> Result<Summary> {
    let file = object::File::parse(binary).context("cannot read the binary")?;
    let code = file
        .sections()
        .filter(|section| section.kind() == SectionKind::Text)
        .map(|section| Ok((section.address(), section.data()?)))
        .collect::<Result<Vec<_>>>()?;
    let mut members = Vec::new();
    let mut member_traces: Vec<Vec<Trace>> = Vec::new();
    let mut member_spans: Vec<Vec<Span>> = Vec::new();
    let mut traces = Vec::new();
    for (member, bytes) in objects {
        let Ok(names) = binary::functions(bytes) else {
            continue;
        };
        let mut functions = Vec::new();
        for name in names {
            if let Some((placed, trace)) = search(&code, bytes, name) {
                functions.push(placed);
                traces.push(trace);
            }
        }
        if functions.is_empty() {
            continue;
        }
        members.push(Member {
            name: member.clone(),
            linked: false,
            stripped: false,
            functions,
            absent: 0,
        });
        member_traces.push(std::mem::take(&mut traces));
        member_spans.push(binary::spans(bytes));
    }
    let names = symbol_names(&file);
    for ((member, traces), spans) in members.iter_mut().zip(&member_traces).zip(&member_spans) {
        anchor(member, traces, spans);
        name_places(member, traces, &names);
    }
    share(&mut members, &member_traces, &names);
    for member in &mut members {
        member.linked = member
            .functions
            .iter()
            .all(|item| item.status == Status::Found);
        let has = |status| member.functions.iter().any(|item| item.status == status);
        member.stripped = !member.linked && has(Status::Found) && !has(Status::Ambiguous);
    }
    let before = members.len();
    if !all {
        members.retain(|member| {
            member
                .functions
                .iter()
                .any(|item| item.status != Status::Absent)
        });
        for member in &mut members {
            let before = member.functions.len();
            member
                .functions
                .retain(|item| item.status != Status::Absent);
            member.absent = before - member.functions.len();
        }
    }
    let unplaced = before - members.len();
    let found = members
        .iter()
        .flat_map(|member| &member.functions)
        .filter(|item| item.status == Status::Found);
    Ok(Summary {
        linked: members.iter().filter(|member| member.linked).count(),
        stripped: members.iter().filter(|member| member.stripped).count(),
        found: found.clone().count(),
        found_bytes: found.map(|item| item.size).sum(),
        unplaced,
        members,
    })
}

/// Settles each place where functions of several members were found. Short functions
/// and variant builds of one source (`printf` and `wprintf` once relocations are masked)
/// share bytes, so the place stays `found` only for a claimant whose member has every
/// other function found, when exactly one has; every other claimant is `ambiguous`.
/// Copies of one function, in archives that differ elsewhere, count as one claimant, the
/// earliest winning, and the binary's
/// symbols, when they name the place after some claimants only, pick among those.
fn share(members: &mut [Member], traces: &[Vec<Trace>], names: &Names) {
    let complete: Vec<bool> = members
        .iter()
        .map(|member| {
            member
                .functions
                .iter()
                .all(|item| item.status == Status::Found)
        })
        .collect();
    let copies = copies(traces, members);
    let mut claims: BTreeMap<u64, Vec<(usize, usize)>> = BTreeMap::new();
    for (member, entry) in members.iter().enumerate() {
        for (function, item) in entry.functions.iter().enumerate() {
            if let (Status::Found, Some(address)) = (item.status, item.address) {
                claims.entry(address).or_default().push((member, function));
            }
        }
    }
    for (address, claimants) in claims
        .into_iter()
        .filter(|(_, claimants)| claimants.len() > 1)
    {
        let named: Vec<(usize, usize)> = claimants
            .iter()
            .copied()
            .filter(|&(member, function)| {
                names_at(names, address, &members[member].functions[function].name)
            })
            .collect();
        let pool = if named.is_empty() { &claimants } else { &named };
        let mut groups: Vec<usize> = pool
            .iter()
            .map(|&(member, function)| copies[member][function])
            .collect();
        groups.sort_unstable();
        groups.dedup();
        let mut whole = pool
            .iter()
            .filter(|&&(member, _)| complete[member])
            .map(|&(member, function)| copies[member][function])
            .collect::<Vec<_>>();
        whole.sort_unstable();
        whole.dedup();
        let winner = match (groups.as_slice(), whole.as_slice()) {
            ([only], _) | (_, [only]) => Some(*only),
            _ => None,
        };
        let keep = pool
            .iter()
            .copied()
            .find(|&(member, function)| Some(copies[member][function]) == winner);
        let names: Vec<String> = claimants
            .iter()
            .map(|&(member, function)| {
                format!(
                    "{}:{}",
                    members[member].name, members[member].functions[function].name
                )
            })
            .collect();
        for (index, &(member, function)) in claimants.iter().enumerate() {
            if Some((member, function)) == keep {
                continue;
            }
            let item = &mut members[member].functions[function];
            item.status = Status::Ambiguous;
            item.address = None;
            item.places = Some(1);
            item.shared = names
                .iter()
                .enumerate()
                .filter(|&(other, _)| other != index)
                .map(|(_, name)| name.clone())
                .collect();
        }
    }
}

/// For each function of each member, a number shared by every function of that name with
/// the same bytes, relocated fields aside: archives of several SDK versions hold copies of
/// one function in versions of a member that differ elsewhere.
fn copies(traces: &[Vec<Trace>], members: &[Member]) -> Vec<Vec<usize>> {
    let mut first: BTreeMap<(&str, &[Option<u8>]), usize> = BTreeMap::new();
    members
        .iter()
        .zip(traces)
        .map(|(member, traces)| {
            member
                .functions
                .iter()
                .zip(traces)
                .map(|(item, trace)| {
                    let next = first.len();
                    *first
                        .entry((item.name.as_str(), trace.print.as_slice()))
                        .or_insert(next)
                })
                .collect()
        })
        .collect()
}

/// What the search for one function left, beyond its status.
struct Trace {
    /// Every address whose code equals the function's.
    at: Vec<u64>,
    /// The object's section holding the function, and its offset there.
    section: usize,
    offset: u64,
    /// The function's bytes, `None` where a relocation patches them.
    print: Vec<Option<u8>>,
}

/// The function names the binary's symbol table gives, by address.
type Names = BTreeMap<u64, Vec<String>>;

fn symbol_names(file: &object::File<'_>) -> Names {
    let mut names = Names::new();
    for symbol in file.symbols() {
        if symbol.kind() != SymbolKind::Text {
            continue;
        }
        if let Ok(name) = symbol.name().map(str::to_owned) {
            names
                .entry(binary::code_address(file, &symbol).0)
                .or_default()
                .push(name);
        }
    }
    names
}

/// Whether the binary names a function `name` at `address`.
fn names_at(names: &Names, address: u64, name: &str) -> bool {
    names
        .get(&address)
        .is_some_and(|here| here.iter().any(|item| item == name))
}

/// Settles a function with several places by the binary's symbols: the one place the
/// binary names after the function is its place.
fn name_places(member: &mut Member, traces: &[Trace], names: &Names) {
    for (item, trace) in member.functions.iter_mut().zip(traces) {
        if item.status != Status::Ambiguous {
            continue;
        }
        let named: Vec<u64> = trace
            .at
            .iter()
            .copied()
            .filter(|&address| names_at(names, address, &item.name))
            .collect();
        if let [place] = named.as_slice() {
            item.status = Status::Found;
            item.address = Some(*place);
            item.places = None;
        }
    }
}

/// Settles a function with several places by a function of the same member that has one:
/// a member's functions sit in the binary as they do in the object, so the place a found
/// neighbour of the same section puts the function at is its place. An object with a
/// section per function has its same-named sections laid out in order, each at its own
/// alignment, so a neighbour in an earlier section of that name places the function too.
fn anchor(member: &mut Member, traces: &[Trace], spans: &[Span]) {
    let anchors: Vec<(u64, &Trace)> = member
        .functions
        .iter()
        .zip(traces)
        .filter_map(|(item, trace)| Some((item.address?, trace)))
        .collect();
    let mut settled = Vec::new();
    for (index, trace) in traces.iter().enumerate() {
        if trace.at.len() < 2 {
            continue;
        }
        let mut expected = anchors
            .iter()
            .filter_map(|&(address, near)| {
                if near.section == trace.section {
                    let delta = i128::from(trace.offset) - i128::from(near.offset);
                    return u64::try_from(i128::from(address) + delta).ok();
                }
                let start = address.checked_sub(near.offset)?;
                let section = linked_start(spans, near.section, start, trace.section)?;
                section.checked_add(trace.offset)
            })
            .filter(|place| trace.at.contains(place))
            .collect::<Vec<u64>>();
        expected.sort_unstable();
        expected.dedup();
        if let [place] = expected.as_slice() {
            settled.push((index, *place));
        }
    }
    for (index, place) in settled {
        let item = &mut member.functions[index];
        item.status = Status::Found;
        item.address = Some(place);
        item.places = None;
    }
}

/// Where section `to` starts when section `from` of the same name starts at `start`: the
/// sections of that name between them follow in the object's order, each at its alignment.
/// `None` when `to` does not come after `from`.
fn linked_start(spans: &[Span], from: usize, start: u64, to: usize) -> Option<u64> {
    let first = spans.iter().position(|span| span.index == from)?;
    let name = &spans[first].name;
    let mut end = start.checked_add(spans[first].size)?;
    for span in spans[first + 1..].iter().filter(|span| span.name == *name) {
        let at = end.checked_next_multiple_of(span.align)?;
        if span.index == to {
            return Some(at);
        }
        end = at.checked_add(span.size)?;
    }
    None
}

/// Every address in `code` that equals `bytes` in every bit `kept` marks. The
/// longest kept run is compared first, because it rejects most
/// places in one slice comparison.
fn places(code: &[(u64, &[u8])], bytes: &[u8], kept: &[u8]) -> Vec<u64> {
    let (mut anchor, mut run) = ((0, 0), 0);
    for (index, keep) in kept.iter().enumerate() {
        run = if *keep == 0xff { run + 1 } else { 0 };
        if run > anchor.1 {
            anchor = (index + 1 - run, run);
        }
    }
    let (at, length) = anchor;
    let wanted = &bytes[at..at + length];
    let mut found = Vec::new();
    for (address, data) in code {
        let Some(last) = data.len().checked_sub(bytes.len()) else {
            continue;
        };
        for start in 0..=last {
            if data[start + at..start + at + length] != *wanted {
                continue;
            }
            let equal = bytes
                .iter()
                .zip(kept)
                .zip(&data[start..])
                .all(|((want, keep), have)| (want ^ have) & keep == 0);
            if equal {
                found.push(address + start as u64);
            }
        }
    }
    found
}
