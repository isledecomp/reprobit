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

`schedule::check` in `reprobit-check` and Lean's `reorderOk` decide the same thing, so the proof covers the Rust checker only while their verdicts agree. A Rust test generates footprint cases from a fixed seed, grades each with `schedule::check`, and requires the result to equal `proofs/Tests/reorder.cases`, which `REPROBIT_BLESS=1` rewrites; `lake test` grades every case in that file with `reorderOk` and fails on any verdict that differs. A Rust edit that changes a verdict fails the Rust test, and blessing it fails `lake test`.

Given the generated cases, including orders that repeat or drop an index and orders that invert conflicting pairs
When the Rust test runs
Then each line of `proofs/Tests/reorder.cases` holds `schedule::check`'s verdict on its case, and the file mixes accepted and refused cases

Given `proofs/Tests/reorder.cases`
When `lake test` runs
Then `reorderOk` gives every case the verdict the file records, and a changed verdict exits nonzero

## PROOF-3 The Correspondence Checker Agrees With `correspondOk`

`correspond::check` in `reprobit-check` computes `σ` as a fixpoint and checks reads and exits; Lean's `correspondOk` computes the same fixpoint over the same points and checks them, and `correspondOk_sound` proves that its acceptance gives `Checked`, the hypothesis of `run_agrees`. A Rust test grades seeded point graphs with `correspond::check` and requires `proofs/Tests/correspond.cases` to hold its verdicts, which `REPROBIT_BLESS=1` rewrites; `lake test` grades every case with `correspondOk` and fails on any verdict that differs.

Given generated graphs with renames, clobbered writes, joins, loops, extra entries and exits
When the Rust test runs
Then each case line of `proofs/Tests/correspond.cases` holds `correspond::check`'s verdict, and the file mixes accepted and refused cases

Given `proofs/Tests/correspond.cases`
When `lake test` runs
Then `correspondOk` gives every case the recorded verdict, and a changed verdict exits nonzero

## PROOF-4 The Rename Checker Agrees With `renameOk`

`rename` accepts a renamed instruction only when `esp` is neither renamed nor a target, every renamed register is named by an operand, no two locations the instruction uses share an image, and the re-encoded instruction's reads and writes are the images of the old ones. Lean's `renameOk` decides the same over numbered locations, and `renameOk_frame` proves that its acceptance gives `Renamed.Sound`'s `frameNew` for a new form that leaves alone what it does not write. A Rust test grades seeded footprints with `rename`'s check and requires `proofs/Tests/rename.cases` to hold its verdicts, which `REPROBIT_BLESS=1` rewrites; `lake test` grades every case with `renameOk` and fails on any verdict that differs.

Given generated footprints with renames onto `esp`, renames of unnamed registers, renames that merge two used registers, and new footprints that gain, drop or keep locations
When the Rust test runs
Then each case line of `proofs/Tests/rename.cases` holds the check's verdict, and the file mixes accepted and refused cases

Given `proofs/Tests/rename.cases`
When `lake test` runs
Then `renameOk` gives every case the recorded verdict, and a changed verdict exits nonzero

## PROOF-5 An Equivalence the Correspondence Proves

Where a built function's bytes cannot match its reference's, as when the compiler picked another encoding of the same instruction, the host's `equivalent` (`reprobit_check::equivalent`, which `rbit verify` asks for each add-on whose catalog entry sets `equivalent = true`) decides whether the build computes what the reference does. It pairs the two functions' instructions by index after trailing padding and requires each pair to be one operation on registers that `rename`'s check lets the build's form rename into the reference's, with the same immediates, memory operands, prefixes and relocation targets, branches to the same instruction, and the same instructions entered from outside; then `correspond::check` must accept those points. It returns no reason when it proves the build equivalent and the reason when it does not; it fails only when it cannot read an object or find the symbol. Lean's `equivalent_sound` proves that when `correspondOk` accepts such points, every run of the build from a state that finishes is matched by a run of the reference from the same state, finishing with each observed register equal.

Given a build that encodes `add eax, 0x100` in six bytes and a reference that encodes it in five, and a build whose `jz` takes a 32-bit offset where the reference's takes 8 bits
When `equivalent` runs on each
Then it proves both equivalent

Given a build that renames `edx` to `ecx` throughout the reference
When `equivalent` runs
Then it proves them equivalent

Given a build whose immediate differs, a build whose branch reaches another instruction, a build whose load is relocated where the reference's is not, and a build that renames a register an unrenamed instruction then reads
When `equivalent` runs on each
Then it returns a reason and proves nothing

Given a symbol the build does not define
When `equivalent` runs
Then it fails
