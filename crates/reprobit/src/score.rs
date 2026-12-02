//! `rbit score`: grades each function of a built object against the same
//! symbol in a reference object. Decompilation projects track progress as
//! the share of functions that match, so the summary gives that count, and
//! a grade per function says how far each one is from it.

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::binary::{self, Function};

pub(crate) mod carve;
mod distance;

/// How one function compares with its reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Grade {
    /// Same bytes and the same relocations to the same symbols.
    Exact,
    /// Same instructions; only relocation targets or the bytes the linker
    /// patches differ, such as a string literal's compiler-generated name.
    Reloc,
    /// The instructions differ.
    Different,
    /// The built object does not define the symbol.
    Missing,
}

/// One function's grade.
#[derive(Debug, Serialize)]
pub(crate) struct Scored {
    /// The compile step the function came from, in a project-wide score.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unit: Option<String>,
    pub(crate) name: String,
    pub(crate) grade: Grade,
    pub(crate) size: Option<usize>,
    pub(crate) reference_size: usize,
    /// Share of byte positions that agree, from 0 to 100, after the fields
    /// either side relocates are cleared.
    pub(crate) matching_percent: f64,
    /// Weighted instruction edits from this build to the reference, 0 when the
    /// instructions agree; x86 objects only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) distance: Option<u64>,
    /// The distance of a missing function: 100 per reference instruction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_distance: Option<u64>,
    /// Matched in an earlier project-wide score and no longer does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) regressed: bool,
}

/// Every graded function and the totals.
#[derive(Debug, Serialize)]
pub(crate) struct Summary {
    pub(crate) functions: usize,
    pub(crate) exact: usize,
    pub(crate) reloc: usize,
    pub(crate) different: usize,
    pub(crate) missing: usize,
    /// Functions marked `regressed`.
    pub(crate) regressed: usize,
    /// `exact + reloc` as a share of `functions`, from 0 to 100.
    pub(crate) matched_percent: f64,
    pub(crate) symbols: Vec<Scored>,
}

/// Grades `symbols`, or every function the reference defines when empty.
pub(crate) fn score(reference: &[u8], built: &[u8], symbols: &[String]) -> Result<Summary> {
    let names = if symbols.is_empty() {
        binary::functions(reference).context("in the reference object")?
    } else {
        symbols.to_vec()
    };
    ensure!(
        !names.is_empty(),
        "the reference object defines no functions"
    );
    let bitness = bitness(reference)?;
    let mut scored = Vec::with_capacity(names.len());
    for name in names {
        let wanted = binary::function(reference, &name).context("in the reference object")?;
        let got = binary::function(built, &name).ok();
        scored.push(compared(name, &wanted, got, bitness, false));
    }
    Ok(total(scored))
}

/// Grades the functions `built` defines that `map` places in the linked binary
/// `image`, each against the bytes carved at its address. `symbols` narrows them
/// when not empty. A function the map omits is not graded.
pub(crate) fn score_linked(
    image: &[u8],
    map: &carve::SymbolMap,
    built: &[u8],
    symbols: &[String],
) -> Result<Summary> {
    let image = object::File::parse(image).context("in the reference binary")?;
    let bitness = bitness(built)?;
    let mut scored = Vec::new();
    for name in binary::functions(built).context("in the built object")? {
        let Some(place) = map.get(&name) else {
            continue;
        };
        if !symbols.is_empty() && !symbols.contains(&name) {
            continue;
        }
        let got = binary::function(built, &name).context("in the built object")?;
        let size = match place.size {
            Some(size) => size,
            None => u64::try_from(got.bytes.len())?,
        };
        let wanted = carve::carve(&image, place.address, size)
            .with_context(|| format!("carving {name} from the reference binary"))?;
        scored.push(compared(name, &wanted, Some(got), bitness, true));
    }
    Ok(total(scored))
}

/// `name` graded: `wanted` against `got`, or missing when the build lacks it. A
/// `linked` reference carries no relocations, so equal instructions around the
/// fields the build relocates count as `reloc`.
fn compared(
    name: String,
    wanted: &Function,
    got: Option<Function>,
    bitness: Option<u32>,
    linked: bool,
) -> Scored {
    let Some(got) = got else {
        return missing(name, wanted, bitness);
    };
    let (left, right) = masked_pair(wanted, &got);
    let (grade, matching_percent) = grade(wanted, &got, &left, &right, linked);
    let (distance, max_distance) = match (bitness, grade) {
        (None, _) => (None, None),
        (Some(bits), Grade::Exact | Grade::Reloc) => (Some(0), Some(distance::max(bits, &left))),
        (Some(bits), _) => distance::between(bits, &left, &right)
            .map_or((None, None), |(at, max)| (Some(at), Some(max))),
    };
    Scored {
        size: Some(got.bytes.len()),
        matching_percent,
        distance,
        max_distance,
        grade,
        ..missing(name, wanted, bitness)
    }
}

/// Grades every function of `reference` as missing, for a unit not built yet.
pub(crate) fn unbuilt(reference: &[u8]) -> Result<Vec<Scored>> {
    let bitness = bitness(reference)?;
    binary::functions(reference)?
        .into_iter()
        .map(|name| {
            let wanted = binary::function(reference, &name)?;
            Ok(missing(name, &wanted, bitness))
        })
        .collect()
}

/// `wanted` graded as missing from the build.
fn missing(name: String, wanted: &Function, bitness: Option<u32>) -> Scored {
    let max_distance = bitness.map(|bits| distance::max(bits, &wanted.bytes));
    Scored {
        unit: None,
        name,
        grade: Grade::Missing,
        size: None,
        reference_size: wanted.bytes.len(),
        matching_percent: 0.0,
        distance: max_distance,
        max_distance,
        regressed: false,
    }
}

/// The decoder width for an object's code, for x86 objects.
fn bitness(object_bytes: &[u8]) -> Result<Option<u32>> {
    use object::{Architecture, Object as _};
    Ok(
        match object::File::parse(object_bytes)
            .context("in the object")?
            .architecture()
        {
            Architecture::I386 => Some(32),
            Architecture::X86_64 | Architecture::X86_64_X32 => Some(64),
            _ => None,
        },
    )
}

/// The totals over `scored`.
pub(crate) fn total(scored: Vec<Scored>) -> Summary {
    let count = |grade: Grade| scored.iter().filter(|item| item.grade == grade).count();
    let (exact, reloc) = (count(Grade::Exact), count(Grade::Reloc));
    Summary {
        functions: scored.len(),
        exact,
        reloc,
        different: count(Grade::Different),
        missing: count(Grade::Missing),
        regressed: scored.iter().filter(|item| item.regressed).count(),
        matched_percent: percent(exact + reloc, scored.len()),
        symbols: scored,
    }
}

/// `part / whole` as a percentage rounded to two decimals.
pub(crate) fn percent(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        return 100.0;
    }
    let ratio = f64::from(u32::try_from(part).unwrap_or(u32::MAX))
        / f64::from(u32::try_from(whole).unwrap_or(u32::MAX));
    (ratio * 10_000.0).round() / 100.0
}

/// The bytes with each of `fields` set to zero.
fn masked(function: &Function, fields: &[(usize, usize)]) -> Vec<u8> {
    let mut bytes = function.bytes.clone();
    for (at, length) in fields {
        let end = at.saturating_add(*length).min(bytes.len());
        if let Some(field) = bytes.get_mut(*at..end) {
            field.fill(0);
        }
    }
    bytes
}

/// Both functions with the fields either side relocates cleared.
fn masked_pair(wanted: &Function, got: &Function) -> (Vec<u8>, Vec<u8>) {
    let fields: Vec<(usize, usize)> = wanted
        .relocated
        .iter()
        .chain(&got.relocated)
        .copied()
        .collect();
    (masked(wanted, &fields), masked(got, &fields))
}

fn grade(
    wanted: &Function,
    got: &Function,
    left: &[u8],
    right: &[u8],
    linked: bool,
) -> (Grade, f64) {
    if wanted == got {
        return (Grade::Exact, 100.0);
    }
    if left == right && (linked || wanted.relocated == got.relocated) {
        return (Grade::Reloc, 100.0);
    }
    let length = left.len().max(right.len());
    let agreeing = (0..length)
        .filter(|at| {
            left.get(*at)
                .is_some_and(|byte| right.get(*at) == Some(byte))
        })
        .count();
    // A function that differs never rounds up to a full match.
    (Grade::Different, percent(agreeing, length).min(99.99))
}
