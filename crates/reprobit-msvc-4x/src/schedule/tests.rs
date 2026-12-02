//! PROOF-2: `check` gives every generated case the verdict Lean's `reorderOk` gives it, through
//! `proofs/Tests/reorder.cases`, which `lake test` replays.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use super::{Instruction, Location, check};

/// Generated cases; enough that each kind of order appears many times.
const CASES: usize = 400;
/// Abstract locations a footprint draws from; few, so pairs conflict often.
const LOCATIONS: u32 = 4;

/// xorshift64, so the cases are the same on every run and platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).expect("bound")).expect("index")
    }
}

fn footprint(rng: &mut Rng) -> BTreeSet<Location> {
    (0..LOCATIONS)
        .filter(|_| rng.below(3) == 0)
        .map(Location::Flag)
        .collect()
}

fn instruction(start: usize, rng: &mut Rng) -> Instruction {
    Instruction {
        start,
        bytes: Vec::new(),
        reads: footprint(rng),
        writes: footprint(rng),
        barrier: false,
        depth: 0,
        adjust: 0,
        displacement: None,
    }
}

/// A shuffled order of `count` indices; one in eight repeats an index or drops one.
fn order(count: usize, rng: &mut Rng) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    for last in (1..count).rev() {
        order.swap(last, rng.below(last + 1));
    }
    match rng.below(16) {
        0 if count >= 2 => order[0] = order[1],
        1 if count >= 1 => {
            order.pop();
        }
        _ => {}
    }
    order
}

fn list(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

fn locations(set: &BTreeSet<Location>) -> String {
    list(set.iter().map(|location| match location {
        Location::Flag(index) => index.to_string(),
        other => unreachable!("generated footprints hold only flags, not {other:?}"),
    }))
}

/// One line per case: `<1 accepted | 0 refused> | <reads>/<writes>;… | <order>`.
fn cases() -> String {
    let mut rng = Rng(0x5eed_2026_0b17_cafe);
    let mut text = String::new();
    for _ in 0..CASES {
        let count = rng.below(6);
        let instructions: Vec<Instruction> = (0..count)
            .map(|start| instruction(start, &mut rng))
            .collect();
        let order = order(count, &mut rng);
        let footprints = instructions
            .iter()
            .map(|item| format!("{}/{}", locations(&item.reads), locations(&item.writes)))
            .collect::<Vec<_>>()
            .join(";");
        writeln!(
            text,
            "{} | {footprints} | {}",
            u8::from(check(&instructions, &order).is_ok()),
            list(order.iter().map(usize::to_string))
        )
        .expect("write to a string");
    }
    text
}

/// PROOF-2: the committed cases hold `check`'s verdicts, for `lake test` to compare.
#[test]
fn proof_2_check_verdicts_match_the_cases_lean_replays() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proofs/Tests/reorder.cases");
    let generated = cases();
    let verdicts: Vec<&str> = generated.lines().map(|line| &line[..1]).collect();
    assert!(
        verdicts.contains(&"0") && verdicts.contains(&"1"),
        "the cases need accepted and refused orders"
    );
    if std::env::var_os("REPROBIT_BLESS").is_some() {
        std::fs::write(&path, &generated).expect("write the cases");
    }
    let committed = std::fs::read_to_string(&path).expect("proofs/Tests/reorder.cases");
    assert!(
        committed == generated,
        "schedule::check changed a verdict in proofs/Tests/reorder.cases; if intended, rerun with REPROBIT_BLESS=1, then `just lean::test` must still pass"
    );
}
