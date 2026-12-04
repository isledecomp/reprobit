//! `rbit score`: grades each function of a built object against the same
//! symbol in a reference object. Decompilation projects track progress as
//! the share of functions that match, so the summary gives that count, and
//! a grade per function says how far each one is from it.

use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::binary::{self, Field, Function};
use crate::decode::Isa;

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
    /// instructions agree; objects of an architecture `decode` reads only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) distance: Option<u64>,
    /// The distance of a missing function: 100 per reference instruction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_distance: Option<u64>,
    /// Matched in an earlier project-wide score and no longer does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) regressed: bool,
    /// A matched function whose reference has the same instructions, for a function that
    /// does not match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) twin: Option<Twin>,
    /// Why a verdict hook demoted a match to `different`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hook: Option<String>,
    /// How far a score hook puts a function that does not match from its reference. It ranks
    /// the function and never grades it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) score: Option<u64>,
    /// The reference's bytes outside its relocated fields, and those fields: equal shapes
    /// compile from the same source.
    #[serde(skip)]
    shape: Vec<u8>,
}

impl Scored {
    /// `name` graded missing when no reference bytes are at hand, as when a linked build
    /// lacks a function the map places.
    pub(crate) fn absent(name: &str) -> Self {
        Self {
            unit: None,
            name: name.to_owned(),
            grade: Grade::Missing,
            size: None,
            reference_size: 0,
            matching_percent: 0.0,
            distance: None,
            max_distance: None,
            regressed: false,
            twin: None,
            hook: None,
            score: None,
            shape: Vec::new(),
        }
    }

    /// Whether the function matches its reference.
    pub(crate) fn matched(&self) -> bool {
        matches!(self.grade, Grade::Exact | Grade::Reloc)
    }

    /// Grades a match `different` for `reason`. The instructions still agree, so the distance
    /// stays, but the function never counts as a full match.
    pub(crate) fn demote(&mut self, reason: String) {
        self.grade = Grade::Different;
        self.matching_percent = self.matching_percent.min(99.99);
        self.hook = Some(reason);
    }

    /// The distance a command that minimises one watches: the score hook's where there is
    /// one, else the instruction distance, else the share of bytes that differ, in hundredths
    /// of a percent.
    pub(crate) fn ranking(&self) -> u64 {
        self.score.or(self.distance).unwrap_or_else(|| {
            let differing = (100.0 - self.matching_percent) * 100.0;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a share from 0 to 10000 fits a u64"
            )]
            let differing = differing.round() as u64;
            differing
        })
    }

    /// A function that differs by at most a tenth of its distance from an empty one, or,
    /// without a distance, whose bytes agree for at least 90%: a worker can finish it cheaply.
    pub(crate) fn near(&self) -> bool {
        match (self.grade, self.distance, self.max_distance) {
            (Grade::Different, Some(distance), Some(max)) => distance * 10 <= max,
            (Grade::Different, _, _) => self.matching_percent >= 90.0,
            _ => false,
        }
    }
}

/// A matched function another one can copy its source from.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Twin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unit: Option<String>,
    pub(crate) name: String,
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

/// Grades `symbols`, or every function the reference defines when empty, decoding as `isa`
/// where the step names one.
pub(crate) fn score(
    reference: &[u8],
    built: &[u8],
    symbols: &[String],
    isa: Option<Isa>,
) -> Result<Summary> {
    let names = if symbols.is_empty() {
        binary::functions(reference).context("in the reference object")?
    } else {
        symbols.to_vec()
    };
    ensure!(
        !names.is_empty(),
        "the reference object defines no functions"
    );
    let isa = Isa::of_unit(isa, reference)?;
    let mut scored = Vec::with_capacity(names.len());
    for name in names {
        let wanted = binary::function(reference, &name).context("in the reference object")?;
        let got = binary::function(built, &name).ok();
        scored.push(compared(name, &wanted, got, isa, false));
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
    isa: Option<Isa>,
) -> Result<Summary> {
    let image = object::File::parse(image).context("in the reference binary")?;
    let isa = Isa::of_unit(isa, built)?;
    let mut scored = Vec::new();
    for name in binary::functions(built).context("in the built object")? {
        let Some(place) = map.get(&name) else {
            continue;
        };
        if !symbols.is_empty() && !symbols.contains(&name) {
            continue;
        }
        let got = binary::function(built, &name).context("in the built object")?;
        let wanted = carved(&image, place, &got)
            .with_context(|| format!("carving {name} from the reference binary"))?;
        scored.push(compared(name, &wanted, Some(got), isa, true));
    }
    Ok(total(scored))
}

/// The reference bytes at `place` in the linked binary `image`; `got`'s length stands in
/// when the map gives no size.
pub(crate) fn carved(
    image: &object::File<'_>,
    place: &carve::Place,
    got: &Function,
) -> Result<Function> {
    let size = match place.size {
        Some(size) => size,
        None => u64::try_from(got.bytes.len())?,
    };
    carve::carve(image, place.address, size)
}

/// `name` graded: `wanted` against `got`, or missing when the build lacks it. A
/// `linked` reference carries no relocations, so equal instructions around the
/// fields the build relocates count as `reloc`.
fn compared(
    name: String,
    wanted: &Function,
    got: Option<Function>,
    isa: Option<Isa>,
    linked: bool,
) -> Scored {
    let Some(got) = got else {
        return missing(name, wanted, isa);
    };
    let isa = isa.map(|isa| isa.thumb(wanted.thumb));
    let (left, right) = masked_pair(wanted, &got);
    let (grade, matching_percent) = grade(wanted, &got, &left, &right, linked);
    let (distance, max_distance) = match (isa, grade) {
        (None, _) => (None, None),
        (Some(isa), Grade::Exact | Grade::Reloc) => (Some(0), Some(distance::max(isa, &left))),
        (Some(isa), _) => distance::between(isa, &left, &right)
            .map_or((None, None), |(at, max)| (Some(at), Some(max))),
    };
    Scored {
        size: Some(got.bytes.len()),
        matching_percent,
        distance,
        max_distance,
        grade,
        ..missing(name, wanted, isa)
    }
}

/// Grades every function of `reference` as missing, for a unit not built yet.
pub(crate) fn unbuilt(reference: &[u8], isa: Option<Isa>) -> Result<Vec<Scored>> {
    let isa = Isa::of_unit(isa, reference)?;
    binary::functions(reference)?
        .into_iter()
        .map(|name| {
            let wanted = binary::function(reference, &name)?;
            Ok(missing(name, &wanted, isa))
        })
        .collect()
}

/// `wanted` graded as missing from the build.
fn missing(name: String, wanted: &Function, isa: Option<Isa>) -> Scored {
    let max_distance = isa.map(|isa| distance::max(isa.thumb(wanted.thumb), &wanted.bytes));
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
        twin: None,
        hook: None,
        score: None,
        shape: shape(wanted),
    }
}

/// `function`'s length, its bytes with its relocated fields cleared, then each field's
/// offset and mask, so two functions share a shape only when both agree.
fn shape(function: &Function) -> Vec<u8> {
    let mut shape = function.bytes.len().to_le_bytes().to_vec();
    shape.extend(masked(function, &function.relocated));
    for field in &function.relocated {
        shape.extend(field.offset.to_le_bytes());
        shape.extend(field.clear.len().to_le_bytes());
        shape.extend(&field.clear);
    }
    shape
}

/// Names a matched twin for each function of `scored` that does not match.
fn pair_twins(scored: &mut [Scored]) {
    let matched = Scored::matched;
    let mut donors: HashMap<&[u8], Twin> = HashMap::new();
    for item in scored
        .iter()
        .filter(|item| matched(item) && item.reference_size > 0)
    {
        donors.entry(&item.shape).or_insert_with(|| Twin {
            unit: item.unit.clone(),
            name: item.name.clone(),
        });
    }
    let twins: Vec<Option<Twin>> = scored
        .iter()
        .map(|item| {
            (!matched(item))
                .then(|| donors.get(item.shape.as_slice()).cloned())
                .flatten()
        })
        .collect();
    for (item, twin) in scored.iter_mut().zip(twins) {
        item.twin = twin;
    }
}

/// The totals over `scored`.
pub(crate) fn total(mut scored: Vec<Scored>) -> Summary {
    pair_twins(&mut scored);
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
fn masked(function: &Function, fields: &[Field]) -> Vec<u8> {
    let mut bytes = function.bytes.clone();
    for field in fields {
        for (byte, clear) in bytes.iter_mut().skip(field.offset).zip(&field.clear) {
            *byte &= !clear;
        }
    }
    bytes
}

/// Both functions with the fields either side relocates cleared.
fn masked_pair(wanted: &Function, got: &Function) -> (Vec<u8>, Vec<u8>) {
    let fields: Vec<Field> = wanted
        .relocated
        .iter()
        .chain(&got.relocated)
        .cloned()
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
