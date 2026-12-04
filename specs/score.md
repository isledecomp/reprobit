# Score

A project-wide `rbit score` grades every unit that names a reference object. Long projects
keep thousands of matched functions, and a header edit or a neighbouring change can break one
silently, so the score remembers what matched and names what stopped matching.

## SCORE-1 Regressed Functions Are Named

A project-wide score records each matched function in `reprobit.matched` and marks a recorded function that no longer matches as regressed.

Given a unit whose function `_kept` matched in an earlier project-wide score
When a later build changes `_kept` and `rbit score` runs again
Then `_kept` carries `regressed: true` and the summary counts 1 under `regressed`

## SCORE-2 The Regression Gate

`rbit score --regressions` fails only when a recorded function regressed.

Given a unit with one matched and one different function, scored once
When `rbit score --regressions` runs on the same build
Then it exits 0 though a function differs

Given the matched function then stops matching
When `rbit score --regressions` runs
Then it exits 1

## SCORE-3 Forgetting a Regression

`rbit score --forget` drops each graded function that no longer matches from `reprobit.matched`.

Given a recorded function that regressed
When `rbit score --forget` runs and then `rbit score --regressions`
Then the second run exits 0 and counts 0 under `regressed`

## SCORE-4 Instruction Distance

Each graded function of an architecture DECODE-1 names carries `distance`, a weighted count of the instruction edits that turn it into its reference, and `max_distance`, the distance of an empty function, so an agent can tell a near miss from a rewrite.

Given a reference function and a built one that differ only in an immediate
When `rbit score` grades them
Then the function's `distance` is 1 and `max_distance` is 100 per reference instruction

Given a built function that names another register, moves one instruction, or is missing
When `rbit score` grades it
Then each register change adds 5, each moved instruction adds 60, and a missing function's `distance` equals its `max_distance`

## SCORE-5 A Directory Names the Project

A lone positional argument that is a directory scores the project there, as `status`, `verify` and `diff` take their project directory.

Given a built project whose units name reference objects
When `rbit score <project dir>` runs
Then it grades the same functions as `rbit score --dir <project dir>`

## SCORE-6 The Newest Build Is Graded

A project-wide score grades each unit's object from the newer of the `rbit build` and `rbit verify` builds, as `rbit diff` compares the newer of the two.

Given a unit built once by `rbit build` with a function that differs
When its source is changed to match and `rbit verify` rebuilds it
Then `rbit score` grades the function `exact` and exits 0

## SCORE-7 Functions Carved From a Linked Binary

A step that names `reference-binary` and `reference-symbols` is graded against the functions of a linked binary: each function the step's object defines and the symbol map lists is compared with the bytes at the mapped address range, and the fields the object relocates are cleared on both sides, as an object reference's are.

Given a step whose built MIPS object holds `_exact`, `_linked` (a `jal` carrying a relocation) and `_off`, and a linked ELF whose map places each of them
When `rbit score` runs
Then `_exact` is `exact`, `_linked` is `reloc` though the linker filled in its jump target, and `_off` is `different` with `reference_size` the mapped size

Given an object function the map does not list
When `rbit score` runs
Then that function is not graded

## SCORE-8 Symbol Map Formats

`reference-symbols` reads `name = 0xADDR; // size:0xNN` lines (splat `symbol_addrs.txt`) and `ADDR SIZE NAME` lines in hex; blank lines and `#` or `//` comments are ignored.

Given the same two functions listed once in each format
When `rbit score` runs on each
Then both runs grade the same functions the same way

Given a splat line without `size:`
When `rbit score` runs
Then the function is carved to the length of the built function

## SCORE-9 Linked Scores Feed the Regression Gate

A linked-binary score records matches in `reprobit.matched` like an object score does.

Given a linked-binary step whose function matched in an earlier score
When the build changes that function and `rbit score --regressions` runs
Then the function carries `regressed: true` and the run exits 1

## SCORE-10 A Linked Reference Needs Its Map

A step names both `reference-binary` and `reference-symbols` or neither, and does not also name `reference-object`.

Given a step with `reference-binary` and no `reference-symbols`, or with `reference-object` as well
When any `rbit` command opens the project
Then it fails and names the step

## SCORE-11 MIPS Relocations Mask Only Their Field

A relocated MIPS instruction is masked only in the bits its relocation patches: the low 26 bits for a jump target, the low 16 bits for an immediate. The opcode and registers still compare, so a changed instruction is a mismatch. `rbit locate` masks the same bits.

Given a reference and a built MIPS function that differ only in the opcode of a relocated `jal` or `lw`
When `rbit score` runs
Then the function is graded `different`, while the same pair differing only in the relocated field grades `reloc`

## SCORE-12 A Matched Twin Is Named

Each function that does not match carries `twin`, the unit and name of a matched function whose reference has the same bytes outside its relocated fields and relocates the same fields, so the matched source can be copied to it.

Given a reference defining `_done` and `_copy` with the same instructions loading different symbols, and `_one` and `_two` that differ in an immediate
When `rbit score` grades a build that defines only `_done` and `_one`, both matching
Then `_copy` carries `twin` naming `_done`, and `_two` carries no `twin`

Given a project whose unit's reference defines `_kept` and `_dup` with the same bytes
When `rbit score` grades a build of it that defines only `_kept`
Then `_dup` carries `twin` with the unit `compile.main` and the name `_kept`

## SCORE-13 Progress Shows the Latest Score

`rbit progress [DIR]` prints, for each unit, the matched and total functions of the latest project-wide `rbit score`, and the project totals. `rbit score` records that result in `score.json` in the state directory; `rbit progress` only reads it. With no score recorded it exits 0 and says `no score recorded yet; run rbit score`.

Given a project whose project-wide `rbit score` graded one unit's three functions, two matching
When `rbit progress --json` runs
Then it lists that unit with `matched` 2 and `total` 3, and the totals are 2 and 3

Given a project that was never scored
When `rbit progress` runs
Then it exits 0 and prints `no score recorded yet; run rbit score`

## SCORE-14 Progress Never Builds or Locks

`rbit progress` starts no build, takes no lock, and writes no file.

Given another `rbit build` holds the project lock
When `rbit progress` runs
Then it returns at once and no file under the state directory changes
