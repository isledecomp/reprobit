//! Generated differential cases shared with `lake test`: a seeded generator, and the check
//! that the committed case file holds the verdicts the Rust checker gives today.

use std::path::Path;

/// xorshift64, so the cases are the same on every run and platform.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(crate) fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(bound).expect("bound")).expect("index")
    }
}

/// `items` joined by commas.
pub(crate) fn list<T: ToString>(items: impl IntoIterator<Item = T>) -> String {
    items
        .into_iter()
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Requires `proofs/Tests/<file>` to equal `generated`, whose case lines start with their
/// verdict, `1` or `0`; `REPROBIT_BLESS=1` writes it first.
pub(crate) fn agree(file: &str, generated: &str) {
    let verdicts: Vec<&str> = generated
        .lines()
        .filter_map(|line| line.split_once(" | ").map(|(verdict, _)| verdict))
        .collect();
    assert!(
        verdicts.contains(&"0") && verdicts.contains(&"1"),
        "the cases need accepted and refused verdicts"
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../proofs/Tests")
        .join(file);
    if std::env::var_os("REPROBIT_BLESS").is_some() {
        std::fs::write(&path, generated).expect("write the cases");
    }
    let committed = std::fs::read_to_string(&path).expect("the committed cases");
    assert!(
        committed == generated,
        "a verdict in proofs/Tests/{file} changed; if intended, rerun with REPROBIT_BLESS=1, then `just lean::test` must still pass"
    );
}
