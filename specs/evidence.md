# Evidence

`rbit verify` is the only command that certifies a match, so it is also the one that records
why: each verified function's bytes, the step that built them, and the tools that ran. A
score from an incremental build, a worker's `exact` verdict or a matched record is a hint
until a cold build confirms it, so progress counts only the bytes `rbit verify` confirmed.

## EVIDENCE-1 Each Verified Function Records Its Proof

`rbit verify` grades every function each compile step's reference defines against the step's object from its cold build, writes each verified function to `matches.json` beside the report with its `unit`, `name`, `grade`, `size`, the SHA-256 of its built bytes and the step's `args`, and the report names that file and carries the `rbit` version, the `compiler`, and each toolchain tool in `tools`.

Given a project whose step builds `_f` exactly, `_g` with other instructions and `_h` with another relocation target, and whose target differs
When `rbit verify` runs
Then it exits 1, `matches.json` holds only `_f`, with unit `compile.main`, grade `exact`, size 6, the SHA-256 of its bytes and the step's `args`
And the report carries `rbit`, `compiler`, `tools` and `matches`, the path of `matches.json`

## EVIDENCE-2 Progress Counts Only Verified Bytes

The report's `progress` counts `functions` and `bytes` over every graded function, and `verified` and `verified_bytes` over the verified ones: each `exact` function, and each `reloc` function only when every target is identical; `rbit status` reports the last verification's `progress`, and null before one.

Given the same project
When `rbit verify` runs
Then `progress` is `{functions: 3, verified: 1, bytes: 15, verified_bytes: 6}`, and `rbit status` reports the same `progress`

Given the same project before any verification, after `rbit build` and `rbit score`
When `rbit status` runs
Then its `progress` is null

Given a project whose step builds `_f` and `_g` exactly and `_h` with another relocation target, and whose target is identical
When `rbit verify` runs
Then it exits 0 with `progress` `{functions: 3, verified: 3, bytes: 15, verified_bytes: 15}`
