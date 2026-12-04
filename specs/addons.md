# Add-ons

An add-on is a Lua script `rbit` runs in a sandbox, as Blender runs Python add-ons: Rust
decodes, rebuilds and certifies, and the script proposes. See [docs/addons.md](../docs/addons.md).

## ADDON-1 An Add-on Is a Pinned Lua Catalog Tool

A catalog tool of `kind = "addon"` names its script with `entry = "init.lua"` and pins its download by SHA-256, and `rbit` runs that script on Lua 5.4, or on Luau in a build with the `luau` Cargo feature in place of the default `lua54`.

Given the built-in catalog
When each tool of `kind = "addon"` is read
Then its `entry` is `init.lua` and each of its fetches carries a `sha256`

Given a script that defines a function `propose` returning `{ { "schedule" } }`
When the host loads it and calls `propose`
Then the call returns that table as JSON

Given an installed add-on whose `init.lua` hashes to something other than the catalog's pin
When the host reads the script
Then it is refused naming both digests, and nothing runs

## ADDON-2 The Sandbox Has No Way Out

A script sees no `io`, `os`, `debug`, `package` or `require`, no `load`, `loadfile` or `dofile`, and no `string.dump`, so it can neither touch files nor run bytecode.

Given a script that reads each of those globals
When it runs
Then each is `nil`

Given a precompiled chunk
When the host is asked to load it
Then the load fails as an error and runs nothing

## ADDON-3 Each Call Stops on Its Limits With a Typed Stop

Each call runs under an instruction budget, a memory limit and a timeout, each raisable by a lead; a call that reaches one ends with the stop `budget`, `memory` or `timeout` rather than a script error.

Given a script that loops forever and a budget of 10,000 instructions
When it is called
Then the call stops with `budget`
And with the budget raised past the timeout of 50 ms, it stops with `timeout`

Given a script that builds a 64 MiB string under a 4 MiB memory limit
When it is called
Then the call stops with `memory`

Given `rbit grind` through an add-on whose call stops at its budget, memory limit or timeout
When it runs with the defaults
Then it exits 1 and `stop` is `addonbudget`, `memory` or `addontimeout`, and its text names `--addon-budget`, `--addon-memory` or `--addon-timeout`
And with that flag raised (`--addon-budget` counts instructions, `--addon-memory` MiB, `--addon-timeout` seconds) the grind finds the rewrite, and the MCP `grind` tool takes the same names

Given a script that calls `error("no")`
When it is called
Then the call fails with the script's message, not a stop

## ADDON-4 A Script Lists an Object Only Through a Handle

A script reaches an object only through a handle `rbit` made from bytes it read. A handle lists its symbols and sections (`name`, `address`, `size`, `kind`), a function's bytes as a Lua string, and a function's relocations (`offset`, `target`, `kind`, `raw`, `addend`).

Given a handle on an i386 COFF function that calls `_g` and reads `_data`
When a script asks for the function's relocations
Then it gets each one's offset within the function, its target and its kind
And a symbol the object lacks gives `nil` and a reason

## ADDON-5 `rbit.decode` Decodes Every Architecture the Decoder Reads

`rbit.decode(handle_or_isa, bytes)` returns each instruction's `offset`, `bytes`, `text`, opcode key `op`, `registers` and `immediate` (its first immediate operand as an integer, or `nil`), for an object's own architecture or a named one. On 32-bit x86 each instruction also has `mnemonic`, `form`, `regs` (full 32-bit names), `displacement` and `flow`, as `reprobit_check::describe` derives them.

Given a big-endian MIPS function `addiu sp, sp, -8; jr ra; nop`
When a script decodes it
Then it gets three instructions whose text names `addiu` and `jr`, and two equal words share an op key
And the `addiu` has `immediate` -8 and the `jr` has none

Given an unknown instruction set name
When a script decodes with it
Then the call fails naming the set

## ADDON-6 No Path or `io` Reaches a File

The global `rbit` holds only `decode`, `encode`, `patch` and `rewrite`, and none takes a path; a script that passes one is refused.

Given a script that tries `io.open`, `require`, and a path in place of a handle
When it runs
Then each fails and no file is read

## ADDON-7 `rbit.rewrite` Applies a Rewrite Only When the Checker Accepts It

`rbit.rewrite(handle, args)` runs the rewrite `args` through `reprobit_check::rewrite` on a copy of the handle's bytes. It returns a new handle when the checker accepts, or `nil` and the checker's reason when it refuses. It never writes a file and never changes the handle it was given.

Given two independent moves in a function
When a script reorders them
Then it gets a new handle with the moves swapped, and the old handle is unchanged

Given a move and an add that reads its result
When a script reorders them
Then it gets `nil` and a reason

## ADDON-13 `rbit.patch` Writes Bytes Into a Copy, Clear of Relocations

`rbit.patch(handle, symbol, offset, bytes)` returns a new handle whose function `symbol` holds `bytes` at `offset`, or `nil` and a reason when they run past the function's end or overlap a field a relocation patches; it never changes the handle it was given, and `rbit` applies only the `rbit.rewrite` arguments a script proposes, never a patched handle.

Given an i386 function `mov eax, 1; ret`
When a script patches `02 00 00 00` at offset 1
Then the new handle's function is `mov eax, 2; ret`, and the old handle's is unchanged

Given a function that calls `_g`
When a script patches a byte of the call's relocated field, or bytes past the function's end
Then it gets `nil` and a reason naming the relocation or the end

## ADDON-14 `rbit.encode` Re-encodes a Decoded Instruction

`rbit.encode(handle_or_isa, instruction)` takes one instruction as `rbit.decode` returns it, with its `registers` or `immediate` changed, and returns bytes of the same length that decode to the same `op` with exactly those registers and immediate, or `nil` and a reason when no encoding does. On x86 iced-x86's encoder writes them; on every other set the host searches the instruction's bit fields, and its decoder checks each candidate.

Given, for each instruction set, a base instruction and the same instruction with other registers and immediate, both as that set's assembler writes them (GNU as for MIPS, R3000, R5900, Allegrex and SH; armips for RSP; llvm-mc for x86, PowerPC, ARM, Thumb and AArch64)
When a script decodes the base, sets the other's `registers` and `immediate`, and encodes it
Then it gets the other instruction's bytes

Given an i386 `add eax, 1` whose immediate is set to 1000
When a script encodes it
Then it gets `nil` and a reason, as the 8-bit form cannot hold it

## ADDON-8 Lua Proposes and `rbit` Applies Only What the Checker Accepts

The in-process path calls a script's `propose(built, reference, symbol)`, which returns a list of argument lists. Each one is run through `reprobit_check::rewrite` on a fresh copy of the built object. An accepted proposal is applied; a refused one is reported with the checker's reason and never applied. A script that fails, or returns another shape, is an error.

Given a built function whose two independent moves the reference holds in the other order
When the script proposes the swap
Then the proposal is applied and the result has the reference's bytes

Given a move and an add that reads its result
When the script proposes swapping them
Then the proposal is refused with the checker's reason and nothing is applied

## ADDON-10 The Script Searches and the Host Only Describes and Certifies

The `rbit` global offers no proposal search, so `catalog/addons/msvc-4x/init.lua` finds its rewrite chains in Lua from `rbit.decode`, each handle's bytes and relocations, and trial rewrites through `rbit.rewrite`.

Given the sandbox
When a script reads `rbit.propose`
Then it is `nil`

Given a function whose two independent moves the reference holds in the other order
When `init.lua` proposes
Then its proposals hold the schedule that swaps them, and the host applies it

Given a function that needs a mirrored compare and then a register rename to reach its reference
When `init.lua` proposes
Then it proposes that chain, and the host applies it to the reference's bytes

## ADDON-11 The `msvc-4x` Script Proposes What the `msvc-4x` Binary Did

The catalog's `msvc-4x` add-on is the script `catalog/addons/msvc-4x/init.lua`. On the objects the binary's tests build, its proposals equal the ones the binary printed before it was removed, recorded in `crates/reprobit/src/addon/lua/old_proposals.json`.

Given each recorded pair of built and reference objects
When `init.lua` proposes for the recorded symbol
Then its chains equal the recorded ones, and the host applies every one

## ADDON-9 A Script Cannot Grade Its Own Work

Whether the built function is equivalent to the reference is decided only by `reprobit_check::equivalent`. Of what a script returns, only each proposal's strings are read, so fields such as `equivalent`, `matched` and `grade` change nothing.

Given a script that returns `{equivalent = true}` for a pair that differs
When `rbit` reports on it
Then the verdict is that the pair differs, with the validator's reason

Given a script that returns `{equivalent = false}` for an identical pair
When `rbit` reports on it
Then the verdict is equivalent

## ADDON-12 The Host Runs the Add-on and Proves Equivalence

`rbit grind` runs each add-on's `init.lua` in-process and applies its proposals in the host. For a catalog entry that sets `equivalent = true`, `rbit verify` asks the host's checker, never a process, whether a `different` function is equivalent to its reference.

Given a project whose add-on `init.lua` proposes the schedule that swaps two independent moves
When `rbit grind` runs on the function
Then the rewrite is saved as `{addon, args: ["schedule", ...]}` and the function matches

Given an add-on with `equivalent = true` and a function that encodes one instruction differently
When `rbit verify` runs
Then the function is reported in `equivalent`, and one the checker does not prove is not

## ADDON-15 A Project Names the Add-ons That Judge Its Matches in a `[hooks]` Table

`reprobit.toml` may hold a `[hooks]` table, with no key `rbit` does not know. Its `verdict` is a list of add-on ids. Each id must be in `toolchain.tools` and of kind `addon`, and a project that lists one that is not is refused before anything is graded, naming the id. The engine holds the hook point and each add-on holds the compiler or platform fact; no compiler or platform name is in the engine.

Given a project whose `[hooks]` lists `verdict = ["nope"]` and whose `toolchain.tools` lacks `nope`
When `rbit score` runs
Then it fails, naming `nope`, and grades nothing

Given a project whose `[hooks]` lists `verdict = ["fake-cc"]`, a catalog tool that is not an add-on
When `rbit score` runs
Then it fails, naming `fake-cc` and its kind

## ADDON-16 A Verdict Hook Only Demotes a Match

After `rbit` grades a function `exact` or `reloc`, it calls each verdict add-on's `verdict(input)` with a table `{symbol, grade, built, reference, reference_bytes, address}`: `grade` is `"exact"` or `"reloc"`, `built` is a handle on the built object, `reference_bytes` is the reference function's bytes as a string, and `reference` (a handle on the reference object) is set when the step names a `reference-object`, while `address` (where the bytes were carved) is set when the step names a `reference-binary`. It returns `nil` to agree or a string reason, and a reason demotes the function to `different`, with the reason in the `hook` field of its score row. A function graded `different` or `missing` is never passed to a hook, and what a hook returns for one is never read, so a hook cannot promote. A hook that fails or stops at a limit fails the run, naming the add-on. One owner applies the hooks to every grade a project's units get, so `rbit score`, `rbit verify`, `rbit tidy` and the work queue agree.

Given a verdict add-on that returns "addend differs" for `exact` `_f`, and a built object identical to its reference
When `rbit score --json` runs
Then `_f` is `different` with `hook` "addend differs", and the run exits 1
And `rbit score --regressions` exits 1 for a function the record held as matched

Given a verdict add-on that fails if it is called for any grade but `exact` or `reloc`, and a function graded `different`
When `rbit score` runs
Then the function stays `different` with no `hook`, and the run does not fail

Given a verdict add-on that errors
When `rbit score` runs
Then the run fails, naming the add-on and the script's message

## ADDON-17 A Relocation Row Carries Its Addend

`handle:relocations(symbol)` rows carry `addend`: the explicit addend of a RELA entry, as a signed integer, and `nil` where the format keeps the addend in the relocated field (REL), since which bits of the field hold it is the architecture's and so the script's to read.

Given an ELF x86-64 object whose relocation has the addend 12
When a script reads `relocations` of the function
Then the row's `addend` is 12

Given an ELF MIPS object, whose relocations are REL
When a script reads `relocations` of the function
Then the row's `addend` is `nil`

## ADDON-18 The `mips-elf-verdict` Catalog Add-on Demotes a Match That Differs in a Relocation Addend

The catalog add-on `mips-elf-verdict` is a verdict hook for MIPS ELF objects. The engine masks a relocated field when it grades a function, so two functions can grade `reloc` while the addend that field holds differs. For each relocation of the reference function the add-on compares the built function's relocation at the same offset: its type, and its addend, read from the instruction through `rbit.decode` where the format keeps the addend in the field. It returns a reason for a difference, for a relocation the built function lacks or adds, and for a file-local label whose data differs, where both objects define it as a data symbol, by its bytes and by each relocation inside it, as `handle:data` gives them (ADDON-24), and otherwise by its symbol size; it returns `nil` otherwise, and where the reference is a linked binary, which has no relocations to compare.

Given a MIPS ELF reference and built object whose `_f` differs only in the addend of an `R_MIPS_LO16` relocation, and the add-on hooked as the project's verdict
When `rbit score --json` runs
Then `_f` is `different` with a `hook` reason naming the addend, where without the hook it grades `reloc`

Given a built object whose `_f` and `_g` equal their references, relocation addends included
When `rbit score --json` runs
Then neither function is demoted and neither row has a `hook` field

Given a reference and built object whose `_f` loads from a file-local data symbol of the same size, with different bytes
When `rbit score --json` runs with the add-on hooked
Then `_f` is `different` with a `hook` reason naming the data, where without the hook it grades `reloc`

Given a reference and built object whose `_f` loads from a file-local data symbol with the same bytes
When `rbit score --json` runs with the add-on hooked
Then `_f` is not demoted

## ADDON-20 A Source Hook Overrides a Compile Step Before It Runs

A `[hooks]` `source` is a list of add-on ids, each in `toolchain.tools` and of kind `addon`. Before a step builds, `rbit` takes the step's first `source/` input as its source and calls each listed add-on's `source(input)` with `{path, bytes, compiler, args, env}`: `path` is the project-relative path, `bytes` the file's contents as a string, `compiler` the id of the step's compiler (the id before the `:` of `program`, else `toolchain.compiler`), and `args` and `env` the step's own, before the prelude. A step with no `source/` input is not hooked. The add-on returns `nil` or a table with any of `compiler` (an id in `toolchain.tools` or `toolchain.compiler`), `args` (replaces the arguments), `append_args` (follow them) and `env` (extra variables, each winning over the step's). A later add-on sees the earlier one's result. A key not named here, a value of the wrong type, or a `compiler` outside the toolchain is refused, naming the add-on. A new `compiler` replaces the id of `program`, keeping its command. The engine reads no compiler or platform fact from the result. The overrides are part of the step's cache key, so a changed source or a changed result never hits a stale entry.

Given a source add-on that appends `-DX` to `args` when the source holds `// FLAGS: -DX`, and a fake compiler that records its arguments
When `rbit build` runs
Then the compiler's arguments end with `-DX`

Given the same project after the `// FLAGS:` line is edited to `-DY`
When `rbit build` runs again with the cache on
Then the step runs again, and the compiler's arguments end with `-DY`

Given a source add-on that returns `compiler = "nope"`
When `rbit build` runs
Then it fails, naming the add-on and `nope`, and runs no compiler

Given a source add-on that returns a key the engine does not define
When `rbit build` runs
Then it fails, naming the add-on and the key

Given a source add-on that returns `compiler` naming a second tool of the project
When `rbit build` runs
Then that tool's command runs the step instead of the project's compiler

## ADDON-21 The `mwccps2` Add-on Reads a Source's Own Compiler and Flags

The catalog add-on `mwccps2` is a source hook. It reads `// COMPILER: <id>` and `// FLAGS: <options>` from the first four lines of a source, and returns `compiler` as `decompme/ps2/<id>` and the flags split on whitespace as `append_args`. A source with neither line gets `nil` for both, so the step's own compiler and arguments stay.

Given a source whose first line is `// COMPILER: mwcps2-3.0-011126` and whose second is `// FLAGS: -inline off`
When the add-on's `source` runs for it
Then it returns `compiler = "decompme/ps2/mwcps2-3.0-011126"`, `append_args = {"-inline", "off"}` and, because that compiler is an mwcps2 one, the `env` of ADDON-22

Given a source with `// FLAGS:` on its fifth line
When the add-on's `source` runs for it
Then the line is not read

## ADDON-22 The `mwccps2` Add-on Sets `MWCIncludes`

Every mwccps2 compile without `MWCIncludes` set prints "Environment variable 'MWCIncludes' not found". The add-on returns `env = { MWCIncludes = "." }` for a step whose compiler id holds `mwcps2` or `mwccps2`, and no `env` for another compiler. The fact lives in the add-on, not in a catalog `env` field: the `decompme` collection makes its members from one template per platform, so a `ps2` `env` would reach ee-gcc and iop-gcc too.

Given the add-on and a step whose compiler id is `decompme/ps2/mwcps2-3.0.3-020716`
When its `source` runs
Then it returns `env.MWCIncludes`

Given a step whose compiler id is `ee-gcc2.95.3-136`
When its `source` runs
Then it returns no `env`

## ADDON-19 A Score Hook Ranks the Functions That Do Not Match

`[hooks]` may also hold `score`, one add-on id, which must be in `toolchain.tools` and of kind `addon`, and a project that lists one that is not is refused before anything is graded, naming the id. The add-on's global `score(input)` is called for each function graded `different`, with the table a verdict hook gets (`grade` being `"different"`) and the engine's `distance`, and returns a non-negative integer: how far that function is from its reference. The score row carries it as `score`. `rbit triage` lists the functions of one reason in ascending `score`, where the engine's `distance` ranked them before, and `rbit flags` and `rbit grind` record it as the distance their limits watch, in place of the engine's. A score never changes a grade: only the engine's match test and the verdict hooks grade a function `exact` or `reloc`, so a score of 0 certifies nothing. A hook that fails, stops at a limit, or returns anything but a non-negative integer fails the run, naming the add-on.

Given two functions graded `different` that the engine ranks equal, and a score add-on that returns 9 for `_p` and 1 for `_q`
When `rbit triage` runs
Then it lists `_q` before `_p`, and without the hook it lists `_p` first

Given a score add-on that returns 0 for a function graded `different`
When `rbit score --json` runs
Then the function is still `different`, with `score` 0, and the run exits 1

Given a score add-on that returns a negative number, or a string
When `rbit score` runs
Then the run fails, naming the add-on

Given a score add-on that returns 7 and a flag trial that does not match
When `rbit flags` runs
Then the trial's `distance` is 7

## ADDON-23 Every Command That Certifies a Match Goes Through the Verdict Hooks

`--accept` on `rbit grind` and `rbit flags` saves a change only when each function that matched before still matches, and a function a verdict hook demotes does not match. A function that a verdict hook demotes is therefore never counted as matched there, and `rbit flags` does not report a build it demotes as the match. `rbit permute` treats a demoted function as not already matching, and as a near miss where its distance says so.

Given a project whose verdict add-on demotes `_g` in the build a flag makes, and `_g` matching in the build before it
When `rbit flags --accept` finds the flag that matches `_f`
Then it refuses the change, naming `_g` as regressed, and writes nothing

## ADDON-24 A Script Reads a Local Data Symbol

`handle:data(symbol)` returns `{bytes, size, relocations}` for a symbol the object defines in a section that is not code, and has a size: `bytes` are its contents as a string of `size` bytes, and `relocations` list the relocations inside it as `handle:relocations` does, `offset` being within the symbol. It returns `nil` and a reason for a symbol the object lacks, one defined in a code section, one without a size, and one in a section the object does not store.

Given an object with a data symbol of 4 bytes and a relocation inside it
When a script reads `data` of that symbol
Then it gets the 4 bytes, `size` 4 and the relocation at its offset within the symbol

Given an object where the symbol is a function, or does not exist
When a script reads `data` of it
Then it gets `nil` and a reason

## ADDON-30 A `symbols` Hook Replaces the Built-in Symbol-Map Reader

`[hooks]` may hold `symbols`, one add-on id (a string, not a list, as one reader reads a map). The id must be in `toolchain.tools` and of kind `addon`, and a project that names one that is not is refused before anything is graded, naming the id. Where the project names none, the built-in reader stays the default: `name = 0xADDR; // size:0xNN` (splat's `symbol_addrs.txt`) and `ADDR SIZE NAME` in hex. Where it names one, `rbit` passes the add-on's global `symbols(input)` a table `{path, bytes}`, the path of the map file as the step's `reference-symbols` names it and the file's bytes as a string, and the add-on returns a list of `{name, address, size, kind}` where `size` and `kind` may be absent. The engine uses that list in place of the built-in reader everywhere it reads a symbol map, so `rbit score`, `rbit tidy` and the work queue agree. A function the list gives no `size` takes the length of the built function, as with the built-in reader.

Given a linked project whose map is in a format the built-in reader refuses, and a `symbols` add-on that reads that format
When `rbit score --json` runs
Then each function is graded as it is with the same functions in a built-in map, and the run does not fail on the map

Given the same project without the `symbols` key
When `rbit score` runs
Then it fails on the map, naming the file

Given a `symbols` add-on that fails unless its input `path` is the step's `reference-symbols` and its `bytes` are the file's content
When `rbit score` runs
Then the add-on does not fail

Given `[hooks]` lists `symbols = "nope"` and `toolchain.tools` lacks `nope`
When `rbit score` runs
Then it fails, naming `nope`, and grades nothing

## ADDON-31 The Engine Refuses a Symbol List That Is Malformed

`rbit` validates what a `symbols` add-on returns before it uses any of it. It refuses a result that is not a list of tables; an entry with no `name` or one that is not a non-empty string; an `address` that is absent, not an integer or negative; a `size` that is present and not a non-negative integer; a `kind` that is present and not a string; and two entries with the same `name` at different addresses. Two entries with the same name at one address are one symbol. A refusal fails the run, names the add-on and the entry, and grades nothing. An add-on that errors or stops at a limit fails the run the same way.

Given a `symbols` add-on that returns an entry with no `name`, one whose `address` is `"0x10"` or `1.5`, or two entries named `_f` at addresses 16 and 32
When `rbit score` runs
Then it fails, naming the add-on and what is wrong, and grades nothing

Given a `symbols` add-on that returns two entries named `_exact` at one address
When `rbit score` runs
Then `_exact` is graded once, and the run does not fail on the map

## ADDON-32 The `splat-symbols` Catalog Add-on Reads a Splat Symbol Map as the Built-in Reader Does

The catalog add-on `splat-symbols` is a `symbols` hook for splat's `symbol_addrs.txt`: `name = 0xADDR; // type:func size:0x40`. Its address is `0x` hex or decimal, its comment holds `key:value` attributes, of which `size` is the size (`0x` hex or decimal) and `type` is the kind, and it ignores any other attribute. Blank lines and lines that start with `#` or `//` are skipped. It returns the same names, addresses and sizes the built-in reader reads from the same file, so a project that names it grades as it does without it. A line that is not in this syntax fails the add-on, naming the line.

Given a splat map with `type`, `size`, `rom` and `defined` attributes, a decimal address, comment lines and blank lines, and two projects over it, one with `splat-symbols` hooked as `symbols`
When `rbit score --json` runs in each
Then the two reports have the same functions, grades and `reference_size`

Given a map with a line that has no `=`
When `rbit score` runs with `splat-symbols` hooked
Then it fails, naming the add-on and the line number

Given the catalog entry of `splat-symbols`
When its pin is compared with the SHA-256 of `catalog/addons/splat-symbols/init.lua`
Then they are equal

## ADDON-33 The `nm-symbols` Catalog Add-on Reads an `nm` Listing

The catalog add-on `nm-symbols` is a `symbols` hook for the output of `nm`: `ADDR T name`, with the address in hex and a one-letter type. It returns the symbols of type `T`, `t`, `W` and `w`, which are code, with the type as `kind` and no size, and skips every other line, such as data symbols and undefined ones. A project that names it scores correctly over a listing the built-in reader cannot read.

Given an `nm` listing of three functions and a data symbol
When `rbit score --json` runs with `nm-symbols` hooked
Then the three functions grade as they do over the same addresses in splat syntax and the data symbol is not graded

Given the same listing and no hook
When `rbit score` runs
Then it fails, naming the map file

Given the catalog entry of `nm-symbols`
When its pin is compared with the SHA-256 of `catalog/addons/nm-symbols/init.lua`
Then they are equal

## ADDON-40 A Hook Reads the Linked Reference's Symbol Addresses and Checks Relocated Address Bits

For a step graded against a `reference-binary`, the table a verdict or score hook gets also holds `symbol_address(name)`, a function that returns the address the step's symbol map gives `name` as an integer, or `nil` where the map does not list it. The map is the one `rbit` already reads for the step, the built-in reader's or the `[hooks] symbols` add-on's, so a project lists a linker-script symbol there. `symbol_address` is `nil` for a step graded against a `reference-object`. The engine only hands over the map's addresses; the relocation arithmetic is the add-on's.

The `mips-elf-verdict` add-on uses it. A linked reference holds no relocations, so for each built relocation of type `R_MIPS_HI16` or `R_MIPS_LO16` whose target the map places at `S`, it compares the original linked word with the built word whose low 16 bits are replaced by the resolved field: `(S + 0x8000) >> 16` for HI16, and `S` plus the sign-extended low half of the built word for LO16, both taken in 16 bits. A word whose upper 16 bits differ from the built word's, or whose low 16 bits differ from the field, demotes the function, with a reason that names the target. A target the map does not list is not checked.

Given a MIPS ELF object whose `_f` holds a `R_MIPS_HI16` and a `R_MIPS_LO16` against `_sym`, a linked image whose `_f` holds the bits of `S`, and a map that places `_sym` at `S`
When `rbit score --json` runs with `mips-elf-verdict` hooked as the project's verdict
Then `_f` stays `reloc`

Given the same objects and a linked image whose `_f` holds the LO16 bits of `S + 0x10`
When `rbit score --json` runs with the hook
Then `_f` is `different` with a `hook` reason naming `_sym`, and without the hook it grades `reloc`

Given a linked image whose `_f` holds the HI16 bits of a different address than `S`
When `rbit score --json` runs with the hook
Then `_f` is `different` with a `hook` reason naming `_sym`

Given the same project with a reference object in place of the linked image
When a hook reads `input.symbol_address`
Then it is `nil`

## ADDON-41 The `mips-elf-verdict` Add-on Scores a Function by Its Differing Words

The add-on `mips-elf-verdict` also holds `score(input)`, so one add-on can be listed under both `[hooks] verdict` and `[hooks] score` and `rbit triage` ranks by the measure the verdict uses. It returns the count of 4-byte words in which the built function differs from the reference, as AoZ's `fncmp.py` counts them. A word counts as equal when the bytes are the same, or when it holds a relocation of the built function and the instruction is the same apart from the relocated field. A word counts as differing when a relocation or local-data mismatch that the verdict reports sits at its offset, whatever its bytes. A word that only one side has counts as differing. The input is the one ADDON-16 and ADDON-19 give: both functions' bytes and the built function's relocations are in it already, so the engine adds nothing.

Given two functions graded `different`, where the engine's distance ranks `_q` before `_p`, and `_p` differs in 1 word while `_q` differs in 2
When `rbit triage` runs with `mips-elf-verdict` as the project's score
Then it lists `_p` before `_q`, and without the hook it lists `_q` before `_p`

Given a function whose only difference from its reference is the addend of a LO16 relocation
When `mips-elf-verdict` scores it as a score hook
Then the score is 1

## ADDON-42 The `mips-elf-verdict` Add-on Checks Relocated Jump Targets Against the Map

For a step graded against a linked `reference-binary`, the add-on also checks each built relocation of type `R_MIPS_26` (`jal`, `j`) whose target the map places at `S`. The built word's own field, shifted left by 2, is the addend `A` of the REL relocation. The linked word's low 26 bits must equal `((S + A) >> 2) & 0x3ffffff`, and its upper 6 bits must equal the built word's. A word that breaks either demotes the function, with a reason that names the target. A target the map does not list is not checked, and neither is a relocation against a section symbol such as `.text`, which names no function: the symbol table does not say which function the addend lands in, so the add-on leaves such a word as the engine graded it instead of demoting it on a guess. The engine adds nothing to ADDON-40's input.

Given a MIPS ELF object whose `_f` holds a `jal` with an `R_MIPS_26` against `_sym`, a linked image whose `_f` holds the `jal` to `S`, and a map that places `_sym` at `S`
When `rbit score --json` runs with `mips-elf-verdict` hooked as the project's verdict
Then `_f` stays `reloc`

Given the same objects, where the built `jal` field is 2, so the addend is 8, and a linked image that jumps to `S + 8`
When `rbit score --json` runs with the hook
Then `_f` stays `reloc`

Given a linked image whose `_f` jumps to `S + 4` where the map says `S`
When `rbit score --json` runs with the hook
Then `_f` is `different` with a `hook` reason naming `_sym`, and without the hook it grades `reloc`

Given a linked image whose `_f` holds a `j` to `S` where the built word is a `jal`
When `rbit score --json` runs with the hook
Then `_f` is `different`

Given the relocation targets the section symbol `.text`, and a linked image that jumps anywhere
When `rbit score --json` runs with the hook
Then `_f` stays `reloc`

Given the map does not list `_sym`, and a linked image that jumps anywhere
When `rbit score --json` runs with the hook
Then `_f` stays `reloc`
