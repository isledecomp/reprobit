---
trigger: always_on
description: ReproBit rules for commits, match certificates, source style and delegation in matching decompilation projects.
---

# ReproBit Hard Rules

- Keep `reference/`, `.reprobit/`, compilers, and disc images or ROM dumps (`.iso`, `.cue`, `.gcm`, `.rvz`, `.wbfs`) out of commits: they hold copyrighted or machine-local data. Stage by explicit path.
- Treat `rbit verify` reporting `identical` as the only certificate of a match. A clean objdiff score, a passing build or another tool's matching hash does not certify one.
- Write C or C++ for every function C can express, because inline assembly hides the difference. Derive the source from the disassembly, not from bytes or instruction words in `reference/`.
- Exit code 1 from `rbit diff` or `rbit verify` is a negative result, not a tool failure.
- Run `rbit --json` when a script or agent reads the output.
- Leave header and shared-type changes to the lead; a worker owns one source file.
- Before proposing a change to a community project, read its contribution rules, since some refuse AI-written code. Label AI-assisted commits with an `Assisted-by:` trailer.
- Load the `reprobit` skill for setup and builds, `reprobit-match` for one function, `reprobit-coordinate` for a queue of jobs.
