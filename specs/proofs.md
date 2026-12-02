# Proofs

The Lean proofs in `proofs/` back the rewrites and checks `rbit` applies. One Lake package at
the repository root builds them, as bedrock's Lean setup expects, so `just verify` and the
Lean workflow check them on every change.

## PROOF-1 One Lean Pin

`lean-toolchain` at the root is the only Lean pin the proofs build with, and the catalog's `lean` entry names the same release, so `rbit tool run lean:lake` and `just lean::verify` check the proofs with one Lean.

Given the root `lean-toolchain` naming `leanprover/lean4:v4.36.0`
When the catalog's `lean` entry is read
Then its `version` is `4.36.0` and every download URL names `v4.36.0`
And no `lean-toolchain` sits under `proofs/`

## PROOF-2 The Reorder Checker Agrees With `reorderOk`

`schedule::check` in `reprobit-msvc-4x` and Lean's `reorderOk` decide the same thing, so the proof covers the Rust checker only while their verdicts agree. A Rust test generates footprint cases from a fixed seed, grades each with `schedule::check`, and requires the result to equal `proofs/Tests/reorder.cases`, which `REPROBIT_BLESS=1` rewrites; `lake test` grades every case in that file with `reorderOk` and fails on any verdict that differs. A Rust edit that changes a verdict fails the Rust test, and blessing it fails `lake test`.

Given the generated cases, including orders that repeat or drop an index and orders that invert conflicting pairs
When the Rust test runs
Then each line of `proofs/Tests/reorder.cases` holds `schedule::check`'s verdict on its case, and the file mixes accepted and refused cases

Given `proofs/Tests/reorder.cases`
When `lake test` runs
Then `reorderOk` gives every case the verdict the file records, and a changed verdict exits nonzero
