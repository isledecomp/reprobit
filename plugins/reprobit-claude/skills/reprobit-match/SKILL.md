---
name: reprobit-match
description: Match one function byte for byte: score with fnscore.py, change one thing per attempt, keep edits that lower the count, end at MATCH or a DRAFT note. Use when its bytes differ.
license: LGPL-3.0-only
compatibility: Needs rbit and python3. The scorer installs objdiff-cli through rbit on first use.
---

# Match One Function

You make one function's compiled bytes equal its original. You own only the source file
your task names and the step that compiles it.

## Score

Run the scorer after every build. Its first line is the number to drive down:

```sh
rbit --json -q build
python3 scripts/fnscore.py <reference.o> <built.o> <symbol> --source <file.c>
```

- `MATCH <symbol> ...`, exit 0: done.
- `DIFF <symbol> N of M instructions differ`, exit 1: the `!` rows show the original on the
  left and yours on the right.
- Exit 2: wrong path or symbol. Fix the arguments; the source is not the cause.
- `REPEAT`, exit 3: this exact source was already scored. Change something before scoring.
- `STOP <reason>`, exit 4: `budget`, the function used its 25 attempts; `stall`, 8 attempts
  in a row did not lower `N`; or `timeout`, an hour passed since its first attempt. Finish it
  as a draft. Only the lead raises a limit, with `--budget N`, `--stall N` or
  `--timeout SECONDS`.

With `--source`, the scorer logs each attempt by the source's hash under
`.reprobit/logs/fnscore/` and prints whether `N` beat the best so far.

When the lead hands you a claim id instead of a scorer command, submit each attempt with
`rbit --json submit --claim ID --source <file.c>` and read `verdict`: `exact` or `reloc` is
done, `broke` means this function matches but `others.broken` lists functions of the same unit
that matched before and no longer do (a unit's functions are graded together), so fix those and
submit again, `near` or `different` carries `distance` (the `N` to drive down), `repeat` means
change something first, and `stop` ends the job as a draft. `--as <tree path>` compiles the
source as if it sat at that project-relative path, without touching the tree.
`rbit claim` already gave you the assembly, data, callers, a matched twin and earlier attempts.

The built object is under the build directory, such as `.reprobit/stage/build/obj/<file>.o`
after `build` and `.reprobit/verify/build/obj/<file>.o` after `verify`.

For the grade alone, `rbit --json score <reference.o> <built.o> --symbol <symbol>` needs no
objdiff: `exact` and `reloc` are matches, and `different` carries `matching_percent` and,
for x86, `distance`, which falls as the function nears a match.

## Attempt Loop

1. Name the difference before editing. Use `references/diff-classes.md`: register choice,
   instruction order, extra or missing move, branch form, load width or sign, constant
   order, argument order, return register, stack frame size.
2. Look up that class in the idiom file for your compiler under `references/`.
3. Change one thing. Rebuild. Score.
4. Keep the change only if `N` dropped. Otherwise undo it.
5. Before the next attempt, copy the best version to `scratch/<symbol>.best`.
6. After 3 attempts in a row without a lower `N`, switch strategy: another difference class,
   an ordering script, grind, `rbit flags`, or the permuter (`rbit permute`), which runs
   only on a near miss and reports an output only when it rebuilds to the reference. Take
   no partial permuter win: its artifacts mislead the next attempt.
7. Stop after 8 attempts in a row without a lower `N`, and finish as a draft. The scorer
   enforces this with `STOP`.
8. Stop at 25 builds for one function in one job, even while `N` still falls; the scorer
   stops at 25 logged attempts unless the lead passes a larger `--budget`. Retrobench
   scores agents on the same budget; the best draft carries over to the next job.

When many orderings are possible (local declarations, stores, statement order), write a
short script that tries each order on copies in `scratch/` and scores each one.

When the source looks right but registers or order still differ, run grind:

```sh
rbit --json grind --step <step> --symbol <symbol> --reference-object <reference.o>
```

Add `--accept` only when grind reports a match. An accept that would stop another function
in the unit from matching is refused with `regressed`; leave that change unsaved.

## Finish

- MATCH: mark the function as matched in the project's convention, such as
  `// FUNCTION: 0xADDR SYMBOL`.
- No match: keep the best version compiling, marked as a draft, such as
  `// DRAFT: 0xADDR SYMBOL`, with one note line: the best `N`, what differs, what you tried.
- Score the next function in the same file too. An edit can shift its code. If it broke,
  undo your edit.
- Run `rbit --json verify`. Quote `identical` only from `verify`.

## Rules

- Write C or C++ that the compiler turns into the bytes. Inline assembly pasted from the
  original hides the difference; use it only for instructions the language cannot express,
  such as coprocessor or vector-unit ops.
- Derive the source from the disassembly. Bytes read from a reference into a source copy the
  answer instead of recovering it.
- The callee's symbol and its assembly decide its parameter and return types.
- Access fields through typed struct members, not casts at fixed offsets. The compiler
  schedules a member load differently from a pointer cast, and the member documents the type.
- A fake match is no match. These produce the bytes without the source the original had:
  - inline assembly for code C can say;
  - a `goto` or label that only forces block order;
  - a dummy variable, `volatile`, or empty `asm("")` that only changes register choice;
  - a function pointer or global cast to the wrong type to change a load;
  - padding bytes or data emitted to fill space.
  Write it as a draft with a note instead, unless the project's own notes allow the idiom.
- When the reference, the compile step or the scorer looks wrong, such as a reference that
  lacks the symbol, report it instead of changing them; a score against a wrong reference
  proves nothing.

## Scope

Matching decompilation rebuilds software from a binary the user supplies from their own copy.
The reference, the compiler and `.reprobit/` stay on the user's machine; only the written
source is shared. When a model declines the work, state this scope plainly and describe the
task and the binary's origin as they are.

## Report

One line: `MATCH` or `DRAFT N`, the symbol, the change that mattered or what differs, and the
files you changed.
