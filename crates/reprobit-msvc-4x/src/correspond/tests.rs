//! PROOF-3: `check` gives every generated point graph the verdict Lean's `correspondOk` gives
//! it, through `proofs/Tests/correspond.cases`, which `lake test` replays.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use iced_x86::{Instruction, Register};

use super::{GENERAL, Point, check, flags};
use crate::cases::{Rng, agree, list};
use crate::schedule::Location;

/// Generated graphs; enough that each shape appears many times.
const CASES: usize = 600;
/// Registers the graphs use, of `GENERAL`; few, so renames collide often.
const REGISTERS: usize = 4;
/// Flags the graphs use.
const FLAGS: u32 = 2;

/// A location as the case file numbers it: a register by its place in `GENERAL`, a flag
/// after them.
fn number(location: Location) -> usize {
    match location {
        Location::Register(register) => GENERAL
            .iter()
            .position(|&general| general == register)
            .expect("a general register"),
        Location::Flag(bit) => GENERAL.len() + usize::try_from(bit).expect("bit"),
        other => unreachable!("generated graphs hold only registers and flags, not {other:?}"),
    }
}

fn register(rng: &mut Rng) -> Register {
    GENERAL[rng.below(REGISTERS)]
}

fn locations(rng: &mut Rng) -> BTreeSet<Location> {
    let registers = GENERAL[..REGISTERS]
        .iter()
        .map(|&item| Location::Register(item));
    registers
        .chain((0..FLAGS).map(Location::Flag))
        .filter(|_| rng.below(3) == 0)
        .collect()
}

fn point(count: usize, rng: &mut Rng) -> Point {
    let reads = locations(rng);
    let writes = locations(rng);
    let kept = writes
        .iter()
        .copied()
        .filter(|_| rng.below(4) != 0)
        .collect();
    let rho: BTreeMap<Register, Register> = if rng.below(2) == 0 {
        BTreeMap::new()
    } else {
        let mut rho = BTreeMap::new();
        for &from in &GENERAL[..REGISTERS] {
            if rng.below(3) == 0 {
                rho.insert(from, register(rng));
            }
        }
        rho
    };
    let (next, exit) = if rng.below(4) == 0 {
        let exit = GENERAL[..REGISTERS]
            .iter()
            .copied()
            .filter(|_| rng.below(2) == 0)
            .collect();
        (Vec::new(), exit)
    } else {
        let next = (0..=rng.below(2)).map(|_| rng.below(count)).collect();
        (next, Vec::new())
    };
    Point {
        reads,
        writes,
        kept,
        rho,
        next,
        exit,
    }
}

fn numbers(set: &BTreeSet<Location>) -> String {
    list(set.iter().map(|&location| number(location)))
}

/// `reads/writes/kept/rho/next/exit`, with `rho` as `from:to` pairs.
fn site(point: &Point) -> String {
    let rho = list(point.rho.iter().map(|(&from, &to)| {
        format!(
            "{}:{}",
            number(Location::Register(from)),
            number(Location::Register(to))
        )
    }));
    let exit = list(
        point
            .exit
            .iter()
            .map(|&item| number(Location::Register(item))),
    );
    format!(
        "{}/{}/{}/{rho}/{}/{exit}",
        numbers(&point.reads),
        numbers(&point.writes),
        numbers(&point.kept),
        list(&point.next)
    )
}

/// An `identity` line with the locations `check` starts each entry from, then one line per
/// case: `<1 accepted | 0 refused> | <entries> | <site>;…`.
fn cases() -> String {
    let identity: BTreeSet<Location> = GENERAL
        .iter()
        .map(|&register| Location::Register(register))
        .chain(flags(u32::MAX))
        .collect();
    let mut text = format!("identity | {}\n", numbers(&identity));
    let mut rng = Rng(0xc0de_2026_5eed_0003);
    for _ in 0..CASES {
        let count = 1 + rng.below(5);
        let points: Vec<Point> = (0..count).map(|_| point(count, &mut rng)).collect();
        let entries: Vec<usize> = (1..count).filter(|_| rng.below(5) == 0).collect();
        let decoded = vec![Instruction::default(); count];
        writeln!(
            text,
            "{} | {} | {}",
            u8::from(check(&points, &decoded, &entries).is_ok()),
            list(&entries),
            points.iter().map(site).collect::<Vec<_>>().join(";")
        )
        .expect("write to a string");
    }
    text
}

/// PROOF-3: the committed cases hold `check`'s verdicts, for `lake test` to compare.
#[test]
fn proof_3_check_verdicts_match_the_cases_lean_replays() {
    agree("correspond.cases", &cases());
}
