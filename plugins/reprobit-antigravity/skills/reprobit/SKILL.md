---
name: reprobit
description: Rebuild binaries byte for byte with their original compilers through the rbit CLI. Use to set up a matching project, build, diff, grind, verify, or install retro compilers.
license: LGPL-3.0-only
compatibility: Needs rbit on PATH. Win32 compilers need Wine, wibo, or Docker; Linux compilers off Linux need Docker or OrbStack.
---

# ReproBit

`rbit` installs pinned compilers and tools, builds a project from declared inputs only, and
compares every target with its original. Add `--json` to every command and read the JSON.

Exit codes: `0` success, `1` a negative result such as a mismatch (not a failure), `2` an
error whose JSON is `{"error": "...", "kind": "...", "retryable": false}`. `kind` is `io`,
`network`, `usage`, or `failed`. Retry the same call later only when `retryable` is true;
otherwise change the arguments or the project.

## Loop

1. `rbit --json status` returns `next`: do that one thing.
2. `rbit --json setup` installs the compiler and tools and writes `reprobit.lock`.
3. `rbit --json build` rebuilds only the steps whose inputs changed.
4. `rbit --json diff` lists the first differing byte runs with section and RVA.
5. `rbit --json verify` rebuilds from scratch. Only its `identical` field certifies a match.

## Progress

Give each compile step `reference-object = "reference/obj/<file>.obj"`, the original object
the step should equal. Then:

- `rbit --json score` grades every function of every such step: `exact`, `reloc` (only
  relocation targets differ, such as a string literal's generated name), `different` with
  `matching_percent`, or `missing`. `matched_percent` is a hint between verifications.
  x86 functions also carry `distance`, weighted instruction edits to the reference (1 per
  changed immediate, 5 per changed register, 60 per moved instruction, 100 per inserted or
  deleted one), and `max_distance`. Work on the smallest `distance` first; it falls as a
  function nears a match.
- `rbit --json progress` shows matched and total functions per unit from the latest
  `rbit score`. It builds nothing and takes no lock, so it is safe while a build runs; with
  no score yet it says `no score recorded yet; run rbit score`.
- `rbit --json score <reference.obj> <built.obj> --symbol <name>` grades two objects directly.
- `rbit objdiff` writes `objdiff.json`, so objdiff's GUI and `objdiff-cli report generate`
  open the same units and rebuild through `rbit build --object`.

`reloc` is a hint only; `verify` decides whether the linked binary is identical. Progress
counts only what `rbit --json verify` confirmed: its `progress` gives `verified` of `functions`
and `verified_bytes` of `bytes`, counting `exact` functions and `reloc` ones only once every
target is identical, and `rbit status` repeats the last one. Each verified function's proof,
its unit, size, SHA-256 and step `args`, is in the `matches.json` the report names, beside
the report's `rbit` version, `compiler` and `tools`.

Where bytes cannot match, an add-on whose catalog entry sets `equivalent = true` may prove a
`different` function computes what its reference does; the report lists it under `equivalent`
and `progress` counts it in `equivalent` and `equivalent_bytes`, never in `verified`.

## Recompilation

A target rebuilt with another compiler or for another platform cannot be byte-identical.
Declare `[[check]]` entries (a host command with `${BINARY}`, such as
`["rbit", "-q", "tool", "run", "wibo", "--", "${BINARY}"]` for a Win32 console program) and
run `rbit --json behave`: each check runs on the reference and on the artifact, and `agree` is
true when the exit code and output match. Report that as behaviour on those inputs; only
`verify` certifies a match.

## One Function

To match one function, use the `reprobit-match` skill. To write a function no source has
yet, use `reprobit-decompile`. To run several workers, use `reprobit-coordinate`.

The worker loop needs no scorer of its own:

1. `rbit --json triage` lists the functions worth an attempt: `twin` (a matched function
   has the same shape; copy its source), then `near`, `different` and `missing`, each with
   `budget.left` attempts.
2. `rbit --json claim` takes the first unclaimed one, or `--name F`, and returns `claim`, an
   id, with the function's `source`, `assembly`, `data`, `callers`, `twin` and earlier
   `attempts`. Parallel claims never take the same function.
3. `rbit --json submit --claim ID --source FILE` compiles that file in a stage of the
   claim's own and returns `verdict`: `exact`, `reloc`, `near` or `different` with
   `distance`, `missing`, `error`, `repeat`, `broke` (the function matches but `others.broken`
   lists unit functions that matched before and do not now; the claim stays open), or `stop` once the claim's attempts, stall or
   time run out. A `stop` names `next`: `permute` after a near miss, `escalate` (a stronger
   model) otherwise, and `best.source` is the draft to start from.

A function that stays a near miss goes to `rbit --json permute --step S --symbol F`, which
runs decomp-permuter only on a near miss; `rbit --json flags --step S --symbol F` tries one
compiler flag change per compile. Every search, grind included, ends with `stop` `budget`,
`stall` or `timeout`; only the lead raises `--limit`, `--stall` or `--timeout`.

When the source is right but the bytes differ, the compiler's internal numbering often
moved. Search declaration-only preludes:

```sh
rbit --json grind --step compile.main --symbol _transform --reference-object ref/main.obj
```

Add `--accept` to save a match into `reprobit.toml`, then run `verify`. The accept rebuilds
the whole unit first and saves nothing when another function there stops matching; the
reply names those functions in `regressed`. `rbit flags --accept` saves a flag change the
same way. A prelude emits no
code or data, so it copies no bytes from the original. For i386 objects grind also tries
renaming `ebx`, `esi` and `edi`, which every calling convention preserves. Add-ons listed in
`toolchain.tools`, such as `msvc-4x` for MSVC 4.x instruction and operand order, propose
rewrites, and grind saves one only when it makes the function match. After editing a shared
header, `rbit --json repair` drops each saved prelude the build no longer needs.

## Decoders, Demangle, and Tidy

- Decoders: distance, triage, claims, and the permute gate read each object's instructions
  through the decoder its architecture selects: x86 (16-bit from MS-DOS OMF objects, 32-bit,
  64-bit), MIPS (plain, PS1 R3000 with the GTE, PS2 R5900, PSP Allegrex), PowerPC (Gekko, Xenon,
  AltiVec), ARM, Thumb, AArch64, and SuperH. An object of any other architecture has no decoder.
  The N64 RSP is MIPS microcode that no object format marks, so its compile step names it with
  `isa = "rsp"`, and an add-on names it in `rbit.decode("rsp", bytes)`. An add-on re-encodes a decoded instruction with
  other registers or immediate through `rbit.encode`, and tries bytes in a copy of a handle
  through `rbit.patch`; see docs/addons.md.
- A project reads a symbol map in a format other than splat's by naming an add-on in
  `[hooks] symbols`; its `symbols(input)` gets the map's path and bytes and returns
  `{name, address, size?, kind?}` entries, which `rbit` validates and uses in place of the
  built-in reader. See docs/addons.md.
- `rbit --json demangle <symbol>...` reads each name as CodeWarrior, then MSVC, then Itanium.
  Each JSON entry has `symbol`, `mangled`, `scheme` (`codewarrior`, `msvc`, or `itanium`),
  `demangled`, `class`, `method`, `params`, `const`, `static`, and `virtual`. A name no scheme
  reads has `mangled` false and `null` for the rest, and a flag the scheme leaves out is `null`.
- `rbit --json tidy [dir]` lists the project's `extern "C"` declarations of CodeWarrior-mangled
  names (`Add__6PArrayFPv`) in C-family files, with each one's class, method, `kind`, owners, and
  calls; it writes nothing. `rbit tidy --accept` rewrites the calls into C++ (`new`, `delete`,
  `->Method(...)`, `Class::Method(...)`), rebuilds with the step cache, and keeps an edit only
  when every function's grade and match share stay as they were; otherwise the edit is
  `reverted` and the files are put back. The exit status is 0 then. It skips and reports
  operators, nested and template classes, constructors on existing storage, `__dl__` forms,
  `extern "C" { }` blocks, uses that are not calls, and classes with no body in the project.
  A project that does not build as it is stops the command.

## Start a Project

- `rbit --json scan <binary>` reads its debug records, symbols, compiler names, source file
  names, imports and strings without a disassembler; `--draft` adds a `reprobit.toml` with
  the catalog compiler the file names.
- `rbit --json onboard <binary> --dir <new dir>` writes that draft, the binary as the
  reference, a symbol map, an m2ctx-style context file, and the splat or dtk config its
  platform needs; `--split` then runs the splitter. Its `next` lists what is left to write.
  `--template <id>` starts from a catalog template (`rbit --json tool list --kind template`)
  in place of the drafted compiler: its compiler, `[[step]]` patterns and `[paths]` come
  ready.
- `rbit init --compiler <id>` writes `reprobit.toml`; `rbit schema project` prints its schema.
- `rbit import compile_commands.json` prints compile steps from CMake, Ninja, Meson, or Bear.

## Tools

- `rbit --json compilers [<text>]` lists the compilers; `rbit --json tool list [<text>] [--kind <kind>]` searches
  every catalog entry (`compiler`, `tool`, `runtime`, `sdk`, `addon`) by id, tag, or platform
  (`ps2`, `gc`, `n64`, `x86`).
- `rbit tool run <id>[:command] -- <args>` installs on first use, then runs the tool.
- `rbit --json tool remove <id>` deletes an installed tool.
- decomp.me's compilers are `decompme/<platform>/<name>`, such as `decompme/ps2/ee-gcc2.96`.

## Disk

Writing commands sweep idle leftovers once a day, so there is nothing to clean after a job.
`rbit --json space` shows what ReproBit holds; `rbit gc` also frees scratch and anything
else that can be fetched or rebuilt. See the `reprobit-disk` skill.

## Rules

- Write source from the disassembly. Bytes read, copied, or embedded from a reference into a
  source or step would copy the answer instead of recovering it, and `rbit` refuses a step
  that declares a reference as input.
- Keep references, compilers, ROMs, disc images, and `.reprobit/` out of commits: they are
  copyrighted or machine-local. Commit `reprobit.toml` and `reprobit.lock`.
- Report `identical` only from `verify`.
