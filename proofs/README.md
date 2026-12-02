# ReproBit Proofs

Lean 4 soundness theorems for ReproBit rewrites. The package has no
dependencies (no Mathlib). Its `lakefile.toml` sits at the repository root with
`srcDir = "proofs"`, and the root `lean-toolchain` is its one Lean pin, which the
catalog's `lean` entry follows (PROOF-1). Every theorem uses only Lean core axioms
(`propext`, `Classical.choice`, `Quot.sound`); there is no `sorry`, and
`linter.all` with `warningAsError` fails the build on any warning.

`just lean::verify` builds every proof and runs `lake test`, which runs
`proofs/Tests/Main.lean`; `just verify` and the `Lean` workflow run it on each
change. `rbit tool run lean:lake -- build` at the root does the same with the
catalog's Lean.

| Module | Contents |
| --- | --- |
| `ReproBit/Basic.lean` | `run`: execute a program left to right |
| `ReproBit/Permutation.lean` | `run_equivariant`, `callee_saved` |
| `ReproBit/Reorder.lean` | `swap_nonconflicting`, `reorder_sound`, `reorderOk_sound` |
| `ReproBit/Correspondence.lean` | `post_holds`, `run_agrees`, `rename_sound` |
| `ReproBit/Check.lean` | `correspondOk`, `checks_sound`, `correspondOk_sound` |
| `ReproBit/Equivalence.lean` | `equivalent_sound` |
| `ReproBit/Rename.lean` | `renameOk`, `renameOk_esp`, `renameOk_injective`, `renameOk_frame` |
| `ReproBit/Simulation.lean` | `sum_perm`, `sum_flatten`, `op_swap` |

## Theorem 1: Register Permutation (`crates/reprobit/src/rewrite.rs`)

A state is a register file plus memory. A permutation `π` renames registers in
instructions and moves register contents in states; memory is untouched.

- `run_equivariant`: if each instruction's semantics is equivariant
  (`exec (rename π i) (π • s) = π • exec i s`), a renamed program run on a
  renamed state ends in the renamed final state.
- `callee_saved`: let `S` be a register set and `π` fix every register outside
  `S`. If the original program `P` (a) leaves every register in `S` at its
  initial value and (b) produces a result (registers outside `S`, plus an
  observation `obs` of memory that excludes the dead stack region) that does
  not depend on the initial registers in `S`, then the renamed program
  produces the same result from every initial state and also preserves every
  register in `S`.

Hypotheses and the Rust check behind each:

| Hypothesis | Established by |
| --- | --- |
| Equivariance | `rename` refuses any instruction that uses a renamed register implicitly (the `used_registers` versus operand-named check, e.g. `rep movsd`), any byte register the target lacks, and any indirect jump through a table. Every renamed register is therefore an explicit operand, so renaming operands is the whole effect. |
| `π` is a permutation | `rename` checks that the key set of the map equals its value set. |
| `π` fixes everything outside `S` | `rename` checks both ends of every pair against `allowed`, the set `renamable` returns (`esi`, `edi`, plus `ebx` outside ELF). |
| (a) `S` preserved, (b) result independent of `S` inputs | Not checked by the Rust code. They are the calling-convention assumption in the module comment of `rewrite.rs`: callers expect `ebx`, `esi`, `edi` back unchanged, and no caller or callee passes arguments or results in them. The user holds these. |

## Theorem 2: Instruction Reordering

A state maps abstract locations (registers, flags, memory regions) to values.
Each instruction has a read list and a write list.

- Hypothesis `Respects`: an instruction leaves locations outside its writes
  unchanged, and the values it writes depend only on its reads.
- `Conflict i j`: `i` writes something `j` reads or writes, or `j` writes
  something `i` reads.
- `swap_nonconflicting`: two adjacent non-conflicting instructions swap
  without changing the final state.
- `reorder_sound`: instructions are named by index. If `π` is a permutation
  of `0 … n-1` and every pair that `π` places out of original order is
  non-conflicting, then running in `π` order equals running in index order.
  Indices make duplicate instructions distinct occurrences.
- `reorderOk` is a `Bool` checker on concrete lists: `π.isPerm (range n)` and,
  for every pair `p` before `q` in `π`, `p < q` or `conflictb` is false.
  `reorderOk_sound`: if it returns `true`, the reordered program
  `π.map (P[·]!)` computes the same final state as `P` from every initial
  state. `schedule::check` in `crates/reprobit-msvc-4x/src/schedule.rs` is this
  function over the add-on's footprints. A differential test ties the two
  (PROOF-2): the Rust test grades 400 seeded footprint cases with
  `schedule::check` and requires `proofs/Tests/reorder.cases` to hold its
  verdicts (`REPROBIT_BLESS=1` rewrites it), and `lake test` grades the same
  cases with `reorderOk` and fails on any verdict that differs.

The `Respects` hypothesis is a modelling obligation on each instruction set's
footprint table: the Rust footprint function must list every location an
instruction can write, and every location its written values depend on.
Conservative footprints (extra reads or writes) stay sound; missing ones do
not. `schedule::decode` builds them from `iced-x86`'s tables: it adds a read for
each partial or conditional write and each undefined flag, and gives every
branch, branch target, and place another record names a write to a `Control`
location that every instruction reads, so those keep their place. Control flow
stays outside the straight-line model: because barriers never move, every
straight-line run between them is reordered on its own, which is the case the
theorem covers.

Memory is split into one location per stack byte, numbered from `esp` at the
run's start, and one for the rest. An access through a register other than
`esp` lists the rest and every stack byte the run names, since it may reach
any of them, unless the register cannot hold a stack address:
`schedule::frame_registers` finds every register an address computed from
`esp` may reach, and gives up when such an address is stored, pushed, or held
across a call. That a pointer from elsewhere never names this function's
stack is an assumption about the program, as the calling convention is for
Theorem 1: C gives no pointer to memory below a caller's stack pointer. The theorem's instructions are then the operations, not their
encodings: `[esp+d]` at a point where `esp` sits `depth` below the run's start
is the operation on byte `depth + d`, which reads no `esp`. `schedule::emit`
encodes each operation at its new place with `d' = d + depth - depth'`, and
`depth` there is the sum of the earlier `esp` adjustments. Those adjustments
(push, pop, `add` and `sub esp` by a constant) all read and write `esp`, so
they keep their order and each sees the same `depth`. That this encoding
computes the operation is an obligation on the Rust code, like the footprints,
and is not proved in Lean. Faults are outside the model: a moved load that
faults does so at its new place.

## Theorem 3: Point-by-Point Rewrites

Both programs share their instruction indices and control flow graph. Each
point holds an old instruction with `reads` and `writes` and its new form
under `rho`. `kept` lists the writes whose values both forms agree on; the
rest are clobbers, written with values of the new form's own. `σ p` lists
pairs `(n, o)`: on reaching `p`, the new program's location `n` holds the old
program's location `o`.

- `Renamed.Sound`: given inputs equal under `rho`, the new form writes
  `rho w` with the value the old one writes to `w` for each `w` in `kept`,
  takes the same successor, and leaves everything outside its writes alone.
- `Post i σ`: the pairs that hold after `i`, namely those `i` overwrites on
  neither side, plus `(rho w, w)` for each kept write.
- `Checked`: every point is sound, each read `r` finds `(rho r, r)` in `σ`,
  `σ` at a successor is within `Post` of its predecessor, and at an exit every
  observed register `r` has `(r, r)` in `Post`.
- `run_agrees`: from states related by `σ p` at a reachable point, the new
  program finishes whenever the old one does, with equal observed registers.
  `rename_sound` specialises it to a point with only identity pairs.

`correspond::check` in `crates/reprobit-msvc-4x/src/correspond.rs` computes
`σ` over the general registers and flags as the greatest fixpoint, met by
intersection at joins, from identity pairs at the function's start and at
each place another section enters; `run_agrees` covers a run from any of
them. It checks `reads` and `exit`, observing the registers a caller sees at
a `ret` and all general registers at other exits, a superset of the `ret`
set, so `Checked` holds with `obs` as the `ret` set.

`correspondOk` in `ReproBit/Check.lean` is the same check over numbered
points: the fixpoint from identity pairs at the start and each entry, then
reads, edges and exits. `correspondOk_sound` proves that its acceptance gives
`Checked` for every program whose points it describes, with only identity
pairs at the start and each entry, which is what `rename_sound` needs. A
differential test ties it to `correspond::check` (PROOF-3): the Rust test
grades 600 seeded point graphs and requires `proofs/Tests/correspond.cases` to
hold its verdicts, and `lake test` grades them with `correspondOk` and fails
on any that differ.

`Renamed.Sound` is an obligation on the Rust code, as `Respects` is for
Theorem 2:

- `rename::encode` requires every renamed register to be an explicit
  operand, `rho` to be injective on the locations the instruction uses, and
  the re-decoded instruction's footprint to equal `rho` of the original's;
  every write is kept. `renameOk` in `ReproBit/Rename.lean` is the same
  check over numbered locations: `renameOk_esp` shows `esp` stays put,
  `renameOk_injective` that used locations stay apart, and `renameOk_frame`
  that acceptance gives `frameNew` for a new form that leaves alone what it
  does not write. A differential test ties it to `rename`'s `admits` and
  `faithful` (PROOF-4): the Rust test grades 600 seeded footprints and
  requires `proofs/Tests/rename.cases` to hold its verdicts, and `lake test`
  grades them with `renameOk` and fails on any that differ.
- `exchange` rewrites a run of two or three instructions that only its first
  enters, which `Point::run` makes one point. Its new form must have the
  same footprint, and each form's kept writes follow from arithmetic:
  `fld X; fadd Y` and `fld Y; fadd X` push the same sum, since x87 addition
  and multiplication commute; `cmp b, a` with the mirrored condition branches
  as `cmp a, b` does and sets the same `ZF`; and `mov r, [B]; cmp [A], r`
  sets the same `ZF` as `mov r, [A]; cmp [B], r`, since equality is
  symmetric. The other flags, and `r` in the last, are clobbers.
- When a renamed instruction changes length, `layout` moves the
  instructions but keeps the program the theorem reads: each relative
  branch is encoded again to the same instruction it targeted, a branch
  leaving the function without a relocation keeps its place, relocated
  fields keep their bytes, and dropped padding lies after the last jump or
  return where no branch, record, or other section enters.
- `region` rewrites a straight run that only its first instruction enters,
  which `Point::run` makes one point. Its kept writes are the registers and
  flags whose terms the simulator leaves equal in both runs, and memory and
  the x87 state must end with equal terms. A term's value is a function of
  the term and the start state, so equal terms hold equal values.
  `Simulation.lean` proves that the simulator's normal forms keep a term's
  value: sorting a sum's terms (`sum_perm`), flattening a sum inside a sum
  (`sum_flatten`), and sorting the operands of an operation that commutes
  (`op_swap`). That each instruction's term is its semantics rests on
  `iced-x86`'s operand and register tables, as the footprints do.

Memory and x87 state are never renamed, and every form here writes them
with the same values. Calls are modelled by the calling convention, as in
Theorem 1.

## Theorem 4: Translation Validation (`crates/reprobit-msvc-4x/src/equivalent.rs`)

Where a build's bytes cannot match its reference's, `rbit-msvc-4x equivalent`
checks Theorem 3's premises with the build as the old program and the
reference as the new one: each reference instruction is the build's,
renamed as `rename` admits, with the same immediates, memory operands,
prefixes and relocated fields, branching to the same instruction; code
outside enters both at the same instructions; and `correspondOk` accepts.
`equivalent_sound` then gives that every run of the build from the start
that finishes is matched by a run of the reference from the same state,
with each observed register equal. Encodings of one operation may differ,
which is why the bytes may differ: `add eax, imm32` has a five-byte and a
six-byte form, and a `jz` an 8-bit and a 32-bit offset. The verdict rests on
`iced-x86`'s operand tables as Theorem 3's does.
