# Add-ons

An add-on rewrites a step's object after it compiles, for differences between a compiler and
its reference that no source edit reaches. Add-ons are catalog tools of `kind = "addon"`, so
anyone can publish one in their own catalog, and a project uses it without a ReproBit
release. `rbit` itself keeps only rewrites that hold for every compiler, such as
[register renames](project.md#register-renames).

## Protocol

An add-on is a Lua script, `init.lua`, that `rbit` runs in-process in a sandbox. It defines one
global function, `propose(built, reference, symbol)`, and returns a list of argument lists, each
one a rewrite or a chain of rewrites. `built` and `reference` are [handles](#the-rbit-global) on
the two objects and `symbol` is the function's name. A script that does not define `propose`
fails with "the add-on defines no function `propose`"; one that returns `nil` proposes nothing,
and one that returns anything but a list of argument lists fails the call. The
host does the rest:

| Step | Done by |
| --- | --- |
| Suggest rewrites for one function | the script's `propose` |
| Certify and apply a rewrite | the host's checker, `reprobit_check::rewrite`, for every proposal |
| Prove a function that does not match computes what its reference does | the host's checker, `reprobit_check::equivalent`, for an entry that sets `equivalent = true` |

A step names its rewrites, which run in order after any register renames:

```toml
[toolchain]
tools = ["msvc-4x"]

[[step]]
# …
rewrite = [{ addon = "msvc-4x", args = ["schedule", "--symbol", "_transform", "--order", "1,0,2,3"] }]
```

`rbit grind` asks each listed add-on to propose, applies each proposal to a copy, and saves
the first one whose function matches the reference byte for byte. `--family` limits grind to
named families; an add-on's id is its family.

## The `rbit` Global

The only global a script gets besides the standard library below is the table `rbit`. A script
reaches an object only through a handle that `rbit` made from bytes it read, so no function
takes a path and no file is in reach.

| Call | Returns |
| --- | --- |
| `rbit.decode(target, bytes)` | a list with one table per instruction |
| `rbit.encode(target, instruction)` | the instruction's bytes, or `nil` and a reason |
| `rbit.patch(handle, symbol, offset, bytes)` | a new handle, or `nil` and a reason |
| `rbit.rewrite(handle, args)` | a new handle, or `nil` and the checker's reason |
| `handle:symbols()` | a list of `{name, address, size, kind}` |
| `handle:sections()` | a list of `{name, address, size, kind}` |
| `handle:bytes(symbol)` | the function's bytes as a Lua string, or `nil` and a reason |
| `handle:relocations(symbol)` | a list of `{offset, target, kind, raw, addend}`, or `nil` and a reason |
| `handle:data(symbol)` | `{bytes, size, relocations}` of a sized symbol defined outside a code section, or `nil` and a reason |

- **`rbit.decode(target, bytes)`**: `target` is a handle, which names the object's own
  architecture, or an instruction set's name. Each row has `offset`, `bytes` (the instruction's
  bytes as a string), `text`, `op` (the opcode key), `registers` (the register keys) and
  `immediate` (the first immediate operand as an integer, or `nil`).
  `op` and `registers` are 16-digit hex strings, since the keys are 64-bit hashes that Lua
  numbers would round. On 32-bit x86 each row also has `mnemonic`, `form`, `regs` (the full
  32-bit register names), `displacement` (`nil` without one) and `flow`, as the checker
  derives them. A name that is not an instruction set, an object whose architecture has no
  decoder, and a first argument of another type raise an error, as does an unreadable object.
  The names are `x86`, `x86_64`, `mips`, `mipsel`, `r3000`, `r5900`, `allegrex`, `rsp`, `ppc`,
  `xenon`, `altivec`, `arm`, `thumb`, `aarch64`, `sh` and `sh_be`.
- **`rbit.encode(target, instruction)`**: `instruction` is a row `rbit.decode` returned, with
  its `registers` or `immediate` changed. It returns bytes of the same length that decode to
  the same `op` with exactly those registers and immediate, or `nil` and a reason when no
  encoding does, such as an immediate too wide for the field. iced-x86's encoder writes x86;
  for the other sets the host searches the instruction's bit fields and keeps the first word
  its own decoder reads back as asked.
- **`rbit.patch(handle, symbol, offset, bytes)`**: returns a new handle whose function
  `symbol` holds `bytes` at `offset` within it. It returns `nil` and a reason when the bytes
  run past the function's end or overlap a field a relocation patches, and never changes the
  handle it was given. A patched handle is for the script's own trials: `rbit` applies only
  the `rbit.rewrite` arguments a script proposes.
- **`rbit.rewrite(handle, args)`**: `args` is a list of strings in a rewrite's syntax, such as
  `{"schedule", "--symbol", "_f", "--order", "1,0,2"}`. It runs `reprobit_check::rewrite` on a
  copy of the handle's bytes, and returns a new handle when the checker accepts. When it
  refuses, it returns `nil` and the reason. It never writes a file and never changes the handle
  it was given.
- `rbit` offers no proposal search: the script finds its own rewrites, trying each through
  `rbit.rewrite`, and the host still certifies every chain it returns.
- **`handle:symbols()`, `handle:sections()`**: `kind` is the lower-case name of the object
  crate's kind, such as `text` or `data`. `symbols` leaves out unnamed symbols.
- **`handle:bytes(symbol)`, `handle:relocations(symbol)`**: `offset` is within the function,
  `target` is the target's name, `kind` is the normalised kind and `raw` is the format's own
  type number. Rows are sorted. A symbol the object lacks gives `nil` and the reason, so check
  the first value. `addend` is the explicit addend of a RELA-style relocation, a signed integer
  that is `0` where the format stores one; it is `nil` where the format keeps the addend in the
  relocated bytes (REL), so read those from `handle:bytes`.
- **`handle:data(symbol)`**: for a data symbol, `bytes` is its contents as a string of `size`
  bytes, and `relocations` has the rows above with `offset` within the symbol. A function, a
  symbol without a size, one in a section the object does not store (`.bss`) and one the object
  lacks each give `nil` and the reason.

## Sandbox

A script runs on Lua 5.4 with the `table`, `string`, `math` and `utf8` libraries and the base
functions, such as `pcall`, `error`, `ipairs` and `tostring`. It has no `io`, `os`, `debug`,
`package`, `coroutine` or `require`; `load`, `loadstring`, `loadfile` and `dofile` are removed,
and so is `string.dump`. A chunk is loaded as text only, so a precompiled chunk fails to load.

Each call of `propose` also runs under three limits. A call that reaches one stops; `pcall`
cannot catch it, since the host yields the call's thread rather than raising an error.

| Limit | Default | `rbit grind` flag | MCP `grind` argument |
| --- | --- | --- | --- |
| Instructions | 200,000,000 Lua VM instructions | `--addon-budget N` | `addon_budget` |
| Memory | 256 MiB | `--addon-memory MIB` | `addon_memory` |
| Time | 30 seconds | `--addon-timeout SECONDS` | `addon_timeout` |

Each call starts with a fresh count, so a stop in one function's call does not starve the next.
A stop is typed, never a script error: `rbit grind` exits 1 and its `stop` is `addonbudget`,
`memory` or `addontimeout`, and its text names the flag a lead raises. A script that calls
`error` instead fails the call with its own message.

## Propose and Certify

A script only proposes. The host's checker decides each of these, and nothing a script returns
changes them:

- **Applying.** Each proposal's strings go to `reprobit_check::rewrite` on a fresh copy of the
  built object. An accepted proposal is applied; a refused one is reported with the checker's
  reason and never applied. A chain of several rewrites, a multiple of five words, is applied
  in order and only when the checker accepts each.
- **Equivalence.** Whether the built function computes what its reference does is decided only
  by `reprobit_check::equivalent`, which `rbit verify` asks for an entry that sets
  `equivalent = true`. A script cannot grade `equivalent` or `matched`: of what it returns,
  only each proposal's strings are read, so a field such as `equivalent = true` changes
  nothing.
- **Matching.** Only `rbit verify` certifies a match, from bytes the host rebuilt.

The rewrite kinds the checker certifies are `schedule`, `rename`, `exchange` and `region`,
described below. A script cannot add a kind.

## Hooks

A project lists add-ons under `[hooks]` to judge its matches. Each id must also be in
`toolchain.tools`; a listed tool that is not an add-on, or is not there, refuses the project.

```toml
[hooks]
verdict = ["mips-elf-verdict"]
score = "my-scorer"
```

`verdict`, `source` and `variants` are lists of add-ons, and `score` and `symbols` each name one. After the
engine grades a function `exact` or `reloc`, each verdict add-on global `verdict(input)` is
called with a table:

| Field | Value |
| --- | --- |
| `symbol` | the function name |
| `grade` | `"exact"` or `"reloc"` for a verdict hook, `"different"` for a score hook |
| `distance` | the engine's instruction distance, or `nil` where `decode` does not read the architecture |
| `built` | a handle of the built object |
| `reference` | a handle of the reference object; `nil` for a step graded against a linked binary |
| `reference_bytes` | the reference function bytes as a string |
| `address` | the function address in the linked binary, or `nil` for a reference object |
| `symbol_address` | `symbol_address(name)`: the address the step symbol map gives `name`, or `nil` where it lists none; the field itself is `nil` for a reference object |

A linked reference binary holds no per-function symbols, so the host carves the function out by
the step symbol map and passes its bytes and address instead of a handle. The same map answers
`symbol_address`, so a project lists a linker-script symbol there, in the built-in reader's
format or through the `symbols` hook. The host hands over addresses only; what a relocation
resolves to is the add-on's arithmetic.

`verdict` returns `nil` to agree, or a string reason. A reason demotes the function to
`different` and is recorded in the `hook` field of its score row, which appears only then. The
hook can only demote: it is not called for a `different` or `missing` function, and a value it
returns cannot raise a grade. A hook that errors, stops at a limit, or returns anything but `nil`
or a string fails the run, naming the add-on, rather than passing the function.

The `score` add-on global `score(input)` is called with the same table for each function graded
`different`, and returns a non-negative integer: how far the function is from its reference. The
score row carries it as `score`. `rbit triage` lists the functions of one reason in ascending
`score`, and `rbit flags` and `rbit grind` record it as the distance their limits watch, in place
of the engine's. It never changes a grade, so a score of 0 certifies nothing. A hook that errors,
stops at a limit, or returns anything else fails the run, naming the add-on.

Grading in `rbit score`, `verify`, `tidy` and the work queue goes through the hooks, so they
agree. So do the commands that grade a candidate on their own, where they decide a match:
`accept` (`--accept` on `grind` and `flags`) counts a function a verdict hook demotes as not
matching, `flags` does not report a demoted build as the match, and `permute` treats a demoted
function as not already matching and does not report a demoted rebuild as found. `permute`'s
limits watch the permuter's own score, which the `score` hook does not replace, and `grind` takes
a match from its own register or rewrite check, which the verdict hooks do not re-check.

[`catalog/addons/mips-elf-verdict/init.lua`](../catalog/addons/mips-elf-verdict/init.lua) is a
verdict add-on for MIPS ELF objects. It compares each relocation of the reference function with
the built one, by offset, type and addend, and demotes a match where they differ. The addend of a
REL relocation sits in the instruction, so the script reads it through `rbit.decode`. A
file-local label that both objects define as a data symbol is compared by its bytes and the
relocations inside it, read through `handle:data`; any other file-local label is compared by
symbol size. A relocation against a section symbol has no label to read, so its data is not
compared. A linked reference has no relocations, so against one the script checks address bits
instead: for a built `R_MIPS_26` against a symbol the map places at `S`, the linked word's low 26
bits must be `((S + A) >> 2) & 0x3ffffff` for the addend `A` the built field holds shifted left by
2, and its upper 6 bits the built word's; a section symbol or a target the map lacks is left
unchecked. For a built `R_MIPS_HI16` or `R_MIPS_LO16` against a symbol the map places at `S`, the
linked word's immediate must equal the field, `(S + 0x8000) >> 16` for HI16 and `S` plus the
built immediate for LO16, in 16 bits, as AoZ's `fncmp.py` does. A target the map does not list is
not checked.

The same add-on is a `score` hook, so listing it under both `verdict` and `score` makes
`rbit triage` rank by the measure the verdict uses. Its `score(input)` counts the 4-byte words in
which the built function differs from the reference, as AoZ's `fncmp.py` does: a word under a
relocation of the built function is equal when the instruction is the same apart from the
relocated field, a word at which the verdict reports a relocation or local-data mismatch counts
whatever its bytes, and a word only one function has counts. The input already carries both
functions' bytes and the built function's relocations, so the engine passes nothing more.

### The `source` Hook

```toml
[hooks]
source = ["mwccps2"]
```

Before a step builds, `rbit` takes the step's first `source/` input as its source and calls each
`source` add-on's global `source(input)` with a table. A step with no `source/` input is not
hooked.

| Field | Value |
| --- | --- |
| `path` | the source's project-relative path |
| `bytes` | the source's contents as a string |
| `compiler` | the id of the step's compiler: the id before the `:` of `program`, else `toolchain.compiler` |
| `args` | the step's arguments |
| `env` | the step's `env` |

`source` returns `nil` to leave the step as it is, or a table with any of these keys:

| Key | Effect |
| --- | --- |
| `compiler` | a tool id in `toolchain.tools`, or `toolchain.compiler`, that runs the step; the step's command stays |
| `args` | a list of strings that replaces the arguments |
| `append_args` | a list of strings that follows the arguments |
| `env` | a table of extra variables, each winning over the step's |

A later add-on sees the result of the one before. A key not listed, a value of the wrong type, or a
`compiler` outside the toolchain fails the build, naming the add-on. The result is applied before
the step's cache key is computed, and each hook add-on's content digest is part of the key and
of the step's receipt, so an edited source or script never hits a stale entry.

### The `symbols` Hook

`symbols` names one add-on, as a string, that reads the symbol map of a step's
`reference-symbols` in place of the built-in reader. The built-in reader stays the default: it
reads splat's `name = 0xADDR; // size:0xNN` and `ADDR SIZE NAME` in hex.

```toml
[hooks]
symbols = "splat-symbols"
```

The add-on's global `symbols(input)` gets `{path, bytes}`: the map's path as the step names it,
and the file content as a string. It returns a list of `{name, address, size, kind}`. `size` and
`kind` may be absent, and an absent `size` takes the length of the built function. `rbit score`,
`tidy` and the work queue all read the map this way.

The engine checks the list before it uses any of it, and a refusal names the add-on and the
entry. A refused list is one that is not a list of tables, an entry with no `name` or an empty
one, an `address` that is absent, not an integer or negative, a `size` that is present and not a
non-negative integer, a `kind` that is present and not a string, or two entries with one name at
different addresses. Two entries with one name at one address are one symbol. Under Lua 5.4 a
float such as `16.0` is not an integer, so use `tonumber` on a string and `//` for a division.

[`catalog/addons/splat-symbols/init.lua`](../catalog/addons/splat-symbols/init.lua) is a
`symbols` hook for splat's syntax. It reads `name = 0xADDR; // type:func size:0x40`, with a `0x`
hex or decimal address and the `size` and `type` attributes of the comment, ignores any other
attribute, skips blank lines and lines that start with `#` or `//`, and returns the symbols the
built-in reader reads from the same file. A line outside that syntax fails the add-on, naming the
line number. It is a worked example of the hook and the base to copy for a format of your own.

[`catalog/addons/nm-symbols/init.lua`](../catalog/addons/nm-symbols/init.lua) shows that the hook
takes a second format. It reads `nm` output, `ADDR T name` with a hex address, and returns the
code symbols (types `T`, `t`, `W` and `w`) with no size, so each takes the length of the built
function. Data and undefined symbols are skipped. The built-in reader refuses this listing.

## Variants

`[hooks] variants` lists add-ons that propose rewritten sources, for `rbit variants`. Each id must
also be in `toolchain.tools`.

```toml
[hooks]
variants = ["mwcc-search"]
```

`rbit variants --step STEP --symbol SYMBOL` compiles the step's source as trial 1, then asks each variants add-on
for rewrites. A script defines the global `variants(source, symbol)`, taking the source text and
the symbol being matched, and returns a list of `{ name = "...", source = "..." }`. The engine
drops a source it has already compiled, writes each new one to `<state>/variants/<stem>/`,
compiles it through the step's own compiler, and scores it. A variant whose function bytes equal
the reference's is the match and ends the search. The nearest variant seeds the next round, up to
`--rounds` (default 3). The usual limits stop a run: `--limit` (most compiles), `--stall` and `--timeout`, or
the list ending. The engine knows no compiler; every spelling rule lives in the add-on, and a
script cannot certify anything, since only the compile and the byte comparison decide a match.

[`catalog/addons/mwcc-search/init.lua`](../catalog/addons/mwcc-search/init.lua) is the add-on for
CodeWarrior sources. Its rules are tried in list order, seeded ones first, as each spelling
matched in earlier decompilation work:

| Rule | Rewrite |
| --- | --- |
| `truthy-for-ne-zero`, `explicit-ne-zero` | `x != 0` and `x` in a condition, both ways |
| `not-for-eq-zero`, `eq-zero-for-not` | `x == 0` and `!x` in a condition, both ways |
| `swap-declarations` | swap two adjacent local declarations, which sets register order |
| `for-to-while`, `while-to-for` | loop form |
| `pre-increment`, `post-increment`, `increment-for-plus-one` | `++i`, `i++`, `i += 1` |
| `flip-compare` | operand order of `<`, `>`, `<=`, `>=` |
| `hoist-int`, `hoist-unsigned` | read a member used twice once into a local declared first |
| `drop-cast` | remove one cast |
| `local-signedness` | generic, tried last: flip a local between `int` and `unsigned int` |

A rewrite changes one site, inside the body of the function the symbol names, so other functions
in the file are left alone.

## A Worked Example

[`examples/addons/swap-moves/init.lua`](../examples/addons/swap-moves/init.lua) is a short
script that reads both functions with `rbit.decode`, finds the adjacent swap that makes the
built function read as the reference, and proposes the `schedule` for it. Its test,
`addon_8_example_swaps_two_independent_moves_and_checker_certifies_it`, runs it through
`rbit grind`, and the next one shows the checker refusing a swap of dependent instructions the
script proposes just the same.

## Luau

`rbit` builds the host on Lua 5.4, its default `lua54` feature. A build with
`--no-default-features --features mcp,luau` runs it on Luau instead, and `just luau-test` tests
that build. The two features exclude each other, as `mlua` links one Lua per build (see
[Decisions](decisions.md)). Under Luau the instruction budget counts interrupts, meaning calls
and loop turns, rather than VM instructions.

## Trust

An add-on runs in the sandbox above, so it can read only the objects `rbit` hands it. Its
catalog entry pins its download by SHA-256, `reprobit.lock` pins its installed content, and the
content digest joins the step's cache key and its receipt, so `rbit verify` shows which add-on
build shaped each output:

```text
rewrite msvc-4x schedule --symbol _transform --order 1,0,2,3 (sha256 9f2c…)
```

A script whose installed `init.lua` hashes to something other than the catalog's pin is refused
naming both digests, and nothing runs. A rewrite must keep the program's behaviour; the
checker refuses one it cannot show does, and the add-on's own documentation states why each of
its rewrites does.

## Publishing

Add an entry to a catalog the project loads through `REPROBIT_CATALOGS` (see
[Catalog](catalog.md#your-own-catalog)). The script is the one download, and the entry pins it
twice: by the `sha256` of the fetch and by `verify`, which `rbit` checks on every load:

```toml
[tools."my-addon"]
kind = "addon"
summary = "What it rewrites, for which compiler"
version = "1.0.0"
homepage = "https://example.org/my-addon"
license = "MIT"
entry = "init.lua"
equivalent = true
verify = { "init.lua" = "…" }

[[tools."my-addon".get]]
url = "https://example.org/my-addon/init.lua"
sha256 = "…"
as = "init.lua"
```

## `mwccps2`

[`catalog/addons/mwccps2/init.lua`](../catalog/addons/mwccps2/init.lua) is a `source` hook for
projects that build PS2 code with MW CodeWarrior. It reads two comment lines within a source's
first four lines:

```cpp
// COMPILER: mwcps2-3.0-011126
// FLAGS: -inline off
```

`COMPILER` picks the tool `decompme/ps2/<id>`, which must be in `toolchain.tools`, and `FLAGS`
is split on whitespace and appended to the step's arguments. A source with neither line keeps
the step's own compiler and arguments.

Every mwccps2 compile prints "Environment variable 'MWCIncludes' not found" unless the variable
is set. For a step whose compiler id holds `mwcps2` or `mwccps2`, the add-on returns
`env = { MWCIncludes = "." }`. The fact lives in the add-on, not in an `env` on a catalog entry:
the `decompme` collection builds its members from one template per platform, so an `env` there
would reach ee-gcc and iop-gcc as well.

Two effects are not covered. A source's path length changes the code mwccps2 emits, so a
candidate must be scored as if at its real tree path, which belongs to `score` and not to source
metadata. The linker-script bits check is `mips-elf-verdict`'s, through `symbol_address`.

## `msvc-4x`

[`catalog/addons/msvc-4x/init.lua`](../catalog/addons/msvc-4x/init.lua) is the reference add-on, for
i386 COFF objects from MSVC 4.x. It searches in Lua for chains of at most three rewrites (`schedule`, `rename`, `exchange`,
`region`), from `rbit.decode` and each handle's bytes and relocations, trying each through
`rbit.rewrite`. Its rewrite `schedule --symbol <name> --order <i,j,…>` writes a function's
instructions in a new order, numbered from 0 in their current order, and moves each
relocation with its instruction. It proposes the order that rebuilds the reference when both
functions hold the same instructions with the same relocations.

The order is checked before anything is written. It must list every instruction once, and
any two instructions it puts out of program order must not conflict, meaning neither writes
a location the other reads or writes. Locations are the 32-bit general registers, each flag,
each stack byte, the rest of memory, and the x87 and SSE state. A partial or conditional write
also reads its location, and so does an instruction that leaves a flag undefined.

Stack bytes are numbered by their offset from `esp` at the last barrier. An `[esp+d]` operand,
including `lea`, names its bytes rather than `esp`, so it may cross a `push`, a `pop`, or an
`add` or `sub esp` by a constant. Its displacement is rewritten so that it addresses the same
bytes from its new place: `mov edx, [esp+0xc]` moved above `sub esp, 8` becomes
`mov edx, [esp+0x14]`. A displacement that would outgrow its encoding is refused. Those
instructions that move `esp` keep their order among themselves.

An access through another register reaches the stack only through an address computed from
`esp`, such as `lea ecx, [esp+8]` or `mov ebp, esp`, or anything computed from those. Such an
access may reach any stack byte, so it never crosses a stack access when either one writes.
Every other register holds a pointer the function was given or loaded, which points above the
stack this function uses, so its accesses cross stack accesses freely. That holds while no
stack address escapes: when one is stored, pushed, or kept in a register across a call, every
access through another register may reach any stack byte.

Barriers conflict with everything, so they keep their place and their offset:

- branches, calls, returns, privileged and locked instructions;
- instructions that set `esp` other than by a constant, such as `leave`;
- branch targets inside the function;
- places other records name: relocations from other sections, COFF line numbers,
  `CodeView` 4 procedure starts, ends, and block ends, and the end of an FPO prologue.

The add-on refuses a function described by `CodeView` newer than version 4 or by DWARF, and
a function that jumps through a table.

The check is the predicate `reorderOk`, which [`proofs/`](../proofs) proves sound in Lean
(`reorderOk_sound`): a reordering it accepts computes the same machine state, provided each
instruction's footprint lists what it writes and what its writes depend on. The footprints
come from `iced-x86`'s instruction tables.

### `rename`

`rename --symbol <name> --map <i:from:to,…>` renames 32-bit general registers in chosen
instructions, numbered from 0, such as one value's web of definitions and uses, or a stretch
where two registers trade places. `0:edx:ecx,1:edx:ecx` makes instructions 0 and 1 use `ecx`
wherever they named `edx`, along with its `cx`, `cl`, or `ch` forms. It proposes the map that
rebuilds the reference when both functions hold the same instructions, which differ only in
the registers their operands name.

The map is checked before anything is written. Each renamed register is named by an operand
of its instruction, and neither side is `esp`. No two registers an instruction uses become
one. The renamed instruction keeps its relocated fields and reads and writes exactly the
renamed registers of the original. The renamed function must then pass the correspondence
check below.

A renamed memory base can change an instruction's length: `[ebx]` becomes `[ebp+0]`, one byte
longer, because `ebp` as a base needs a displacement. Each instruction then moves to its new
place. Relative branches inside the function are encoded again for their targets' new places,
in the same short or near form, and a branch that leaves the function without a relocation
must keep its place. Relocated fields move with the displacement or immediate that holds them.
`int3` or `nop` padding after the function's last jump or return absorbs the change when
nothing enters it, so the rest of the object keeps its layout. Otherwise the object is laid
out again: symbols, relocations, line numbers, section sizes and file pointers, relocation
addends into the section, `CodeView` 4 procedure and block extents, and FPO sizes move with
the code. `propose` finds such a rename when the two functions differ only in their registers
and their padding.

### `exchange`

`exchange --symbol <name> --at <i,j,…>` rewrites the short run that starts at each listed
instruction into the other of two forms that compute the same values:

| Run at `i` | Becomes | Clobbers |
| --- | --- | --- |
| `fld X` then `fadd Y` or `fmul Y`, of one width | `fld Y` then `fadd X` or `fmul X` | nothing |
| `cmp a, b` then `jb`, `jae`, `je`, `jne`, `jbe`, `ja`, `jl`, `jge`, `jle`, or `jg` | `cmp b, a` then the mirrored branch, such as `jg` for `jl` | every flag the compare sets but `ZF` |
| `mov r, [A]`, `cmp [B], r`, then `je` or `jne` | `mov r, [B]`, `cmp [A], r` | `r`, and every flag but `ZF` |

A compare flips its opcode's direction; `i:fields` instead swaps the `ModRM` fields of a
compare of two registers, the encoding MSVC writes for `cmp r32, r32`. Control may enter a run
only at its first instruction: a branch target, a place another section names, or a line
record inside it refuses the run. Relocated fields must keep their bytes and place. The new run
must read and write the same registers and flags as the old one, and the result must pass the
correspondence check with the run's clobbers dead, meaning nothing reads them before they are
written again. `propose` finds the sites whose new runs match the reference.

Addition and multiplication commute exactly, also after x87 rounding. The one difference is in
NaN payloads: when both operands are NaNs, which payload the result carries can depend on
which one was loaded first.

### `region`

`region --symbol <name> --rewrite <i,j,…[/i:from:to,…]>` reorders one straight run of
instructions and renames registers in it at once, for runs where neither `schedule` nor
`rename` alone keeps the values. `1,0,2/0:eax:ecx,1:ecx:eax` turns `mov eax, a; mov ecx, b;
add eax, ecx` into `mov eax, b; mov ecx, a; add eax, ecx`: the operands trade registers, the sum
stays in `eax`, and `ecx` and the flags end different. The order is a permutation of the run's
indices, and the renames, in `rename`'s syntax, name instructions by their original index.

Both runs execute symbolically from one start state. A value is a term over that state: an
operation the simulator does not interpret is a function of its code and inputs, sums are kept
as sorted lists with a constant, and the two operands of `add`, `imul`, `and`, `or`, `xor`, and
`test` are sorted, since they commute. A load sees the stores before it whose addresses may
overlap its own; addresses that differ only by a constant are apart when the gap covers the
lower access. Memory and the x87 state must end the same. The registers and flags the runs leave
different are the run's clobbers, and the function must pass the correspondence check below
with the run as one point. The run holds no branch or call, control enters it only at its
first instruction, each renamed instruction keeps its length, and relocated fields keep their
bytes and move with their instruction. `esp` is never renamed.

`propose` offers a region when no single `schedule`, `rename`, or `exchange` rebuilds the
reference. It takes the span between the first and last instructions that differ, matches each
of the reference's instructions there to an unused one of the same form and displacement, and
grows the run over the instructions after it until the values it leaves different are dead.

### The Correspondence Check

`rename`, `exchange`, and `region` share one check, Lean Theorem 3 (`rename_sound`). For every
instruction it computes which new register or flag holds which original value, starting from
the original values at the function's start and at every place another section's relocation
names, and joining the paths that meet. It then requires:

- every instruction finds each input where the original's value now lives, on every path that
  reaches it;
- when the function leaves, the registers its caller sees hold the original's values: `eax`,
  `edx`, `ebx`, `esp`, `ebp`, `esi`, and `edi` at a `ret`, and every general register at a tail
  call or at the end of the code.

Calls follow the i386 calling conventions: a call reads `ecx`, `edx`, and the stack, clobbers
`eax`, `ecx`, `edx`, and the flags, and gets `ebx`, `esi`, `edi`, and `ebp` back unchanged. No
caller reads the flags a function returns with. A shift by a count that may be zero keeps the
flags it would set, so it also reads them. A function with a branch out of it other than a
tail call, or with a jump through a table, is refused. Debug records stay as compiled, so a
debugger may show a renamed value in its old register.

### Chains

A proposal holds several rewrites in a row, and the host writes the object only when the
checker accepts all of them:

```lua
return { { "exchange", "--symbol", "_f", "--at", "2", "rename", "--symbol", "_f", "--map", "1:ecx:edx,2:ecx:edx" } }
```

When no single rewrite rebuilds the reference, `propose` searches chains of up to three. Each
rewrite but the last may match the reference only in its instructions' forms, whatever
registers they name, so that a later `rename` finishes it.
