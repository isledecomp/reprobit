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
