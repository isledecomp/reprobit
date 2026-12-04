//! PROOF-4: `admits` then `faithful` give every generated footprint the verdict Lean's
//! `renameOk` gives it, through `proofs/Tests/rename.cases`, which `lake test` replays.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use iced_x86::Register;

use super::{admits, faithful, image};
use crate::cases::{Rng, agree, list};
use crate::correspond::GENERAL;
use crate::schedule::Location;

/// Generated footprints; enough that each refusal appears many times.
const CASES: usize = 600;
/// Registers the footprints use; few, and `esp` among them, so renames collide and hit `esp`.
const REGISTERS: [Register; 4] = [Register::EAX, Register::ECX, Register::EDX, Register::ESP];
/// Flags the footprints use.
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
        other => unreachable!("generated footprints hold only registers and flags, not {other:?}"),
    }
}

fn numbers(set: &BTreeSet<Location>) -> String {
    list(set.iter().map(|&location| number(location)))
}

fn locations(rng: &mut Rng) -> BTreeSet<Location> {
    REGISTERS
        .iter()
        .map(|&register| Location::Register(register))
        .chain((0..FLAGS).map(Location::Flag))
        .filter(|_| rng.below(3) == 0)
        .collect()
}

/// The image of `set` under `rho`, then, half the time, one location added or dropped.
fn renamed(
    rho: &BTreeMap<Register, Register>,
    set: &BTreeSet<Location>,
    rng: &mut Rng,
) -> BTreeSet<Location> {
    let mut image: BTreeSet<Location> = set.iter().map(|&location| image(rho, location)).collect();
    if rng.below(4) == 0 {
        let location = locations(rng).into_iter().next();
        if let Some(location) = location
            && !image.remove(&location)
        {
            image.insert(location);
        }
    }
    image
}

fn case(rng: &mut Rng) -> String {
    let named: BTreeSet<Register> = REGISTERS
        .iter()
        .copied()
        .filter(|_| rng.below(2) == 0)
        .collect();
    let (reads, writes) = (locations(rng), locations(rng));
    let mut rho = BTreeMap::new();
    for &from in &REGISTERS {
        if rng.below(3) == 0 {
            rho.insert(from, REGISTERS[rng.below(REGISTERS.len())]);
        }
    }
    let (new_reads, new_writes) = (renamed(&rho, &reads, rng), renamed(&rho, &writes, rng));
    let accepted = admits(&rho, &named, &reads, &writes)
        .and_then(|()| faithful(&rho, (&reads, &writes), (&new_reads, &new_writes)))
        .is_ok();
    let number = |register: Register| number(Location::Register(register));
    format!(
        "{} | {} | {} | {}/{} | {}/{}",
        u8::from(accepted),
        list(
            rho.iter()
                .map(|(&from, &to)| format!("{}:{}", number(from), number(to)))
        ),
        list(named.iter().map(|&register| number(register))),
        numbers(&reads),
        numbers(&writes),
        numbers(&new_reads),
        numbers(&new_writes),
    )
}

#[test]
/// PROOF-4.
fn proof_4_check_verdicts_match_cases_lean_replays() {
    let mut rng = Rng(0x5eed_4e4a_3e00_0004);
    let mut generated = format!("esp | {}\n", number(Location::Register(Register::ESP)));
    for _ in 0..CASES {
        writeln!(generated, "{}", case(&mut rng)).expect("write to a string");
    }
    agree("rename.cases", &generated);
}
