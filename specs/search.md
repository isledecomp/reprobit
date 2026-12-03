# Search

`rbit variants` searches source spellings of one function: an add-on listed under `[hooks] variants` proposes whole-source rewrites, the engine compiles each through the step's own compiler, scores it against the reference object and reports the first that matches. The engine knows no compiler; which spellings and declaration orders win for a compiler is the add-on's knowledge, so a compiler community ships its own list as a catalog add-on, such as `mwcc-search` (see [docs/search.md](../docs/search.md)). Past gap: `docs/kernel-gaps.md` item 13.

## SEARCH-1 A Variants Hook Names Add-ons the Project Lists

`[hooks] variants` lists add-ons whose `variants(source, symbol)` returns the rewrites to try, in the order to try them; each id must be in `toolchain.tools`, and `rbit variants` without one is refused.

Given a project whose `[hooks] variants` names an add-on that `toolchain.tools` omits
When the project loads
Then it is refused naming `hooks.variants` and the add-on

Given a project with no `[hooks] variants`
When `rbit variants --step compile.main --symbol _f` runs
Then it exits non-zero with an error naming `hooks.variants`

## SEARCH-2 A Matching Variant Is Found by Compiling It

The engine compiles each variant in place of the step's source through the step's compiler, and reports as `found` the first variant whose function bytes equal the reference's, with its `name` and the path of the source it wrote under the project's state directory; the project's own source is never changed, and an add-on's claim that a variant matches is not read.

Given a step whose source `base` compiles to a function that differs from its reference, and an add-on proposing `plain` then `winner`, where only `winner` compiles to the reference
When `rbit variants --step compile.main --symbol _f` runs
Then it exits 0 with `found` named `winner` after 3 compiles, and the written file holds `winner`'s source
And the project's `main.c` still holds `base`

Given an add-on whose variant carries the extra field `matches = true` but compiles to a wrong function
When the search runs
Then it reports no `found`

## SEARCH-3 Variants Are Tried in the Add-on's Order Without Repeats

The engine tries variants in the order the add-on lists them, stops at the first match so a later one is never compiled, and skips a variant whose source it already compiled, the step's own included.

Given an add-on proposing `first`, `repeat-of-base` (the base source), `second` and `third`, where `second` and `third` both match
When the search runs
Then the trials name the base, `first`, then `second`, `repeat-of-base` is not compiled, and `third` is not tried

## SEARCH-4 A Better Variant Seeds the Next Round

When a round ends without a match, the variant with the lowest distance, if it beats the base's, becomes the base for the next call of the hook, up to `--rounds` rounds (default 3), so a win that needs two spellings is found.

Given an add-on that proposes `step` for the original source and `finish` for `step`'s source, where `step` is nearer the reference and `finish` matches
When the search runs
Then `found` is `finish`
And with `--rounds 1` it exits 1 with `stop` `exhausted`

## SEARCH-5 The Search Stops on Its Limits and Reports Failed Compiles

The search stops with the typed `stop` grind uses, `budget`, `stall`, `timeout` or `exhausted`, under `--limit` compiles, `--stall` and `--timeout` seconds; a variant that fails to compile is a trial carrying its `error`, not a failed run.

Given an add-on proposing three variants that all differ from the reference, and `--limit 2`
When the search runs
Then it exits 1 after 3 compiles with `stop` `budget`

Given a variant the compiler rejects, followed by one that matches
When the search runs
Then the rejected trial carries an `error`, and `found` is the second variant

## SEARCH-6 The `mwcc-search` Add-on Tries Its Seeded Spellings Before Generic Ones

The `mwcc-search` catalog add-on lists its rewrites in a fixed order: the spellings that matched CodeWarrior output in past decompilation work come first, the generic ones after, so the likeliest win is compiled first.

Given a function with a `!= 0` test and a plain `int` local, and a compiler that never matches
When the search runs with `mwcc-search`
Then the trial for the `!= 0` rewrite, a seeded spelling, comes before the trial for the signedness rewrite, a generic one

## SEARCH-7 Each Seeded Spelling Rewrites One Construct of the Named Function

Each rewrite changes one site of one construct inside the body of the function the symbol names, and nothing outside it: truthiness against `!= 0` and `== 0`, adjacent local declaration order, `for` against `while`, increment form, compare operand order, a repeated member read hoisted to a local, and a dropped cast.

Given a function whose source needs one of these rewrites to reach a matching compile, and a second function holding the same construct
When the search runs with `mwcc-search`
Then `found` names that rewrite, and the second function's source is as it was

## SEARCH-8 The Engine Holds No Compiler Fact and the Add-on Is Pinned

Which spellings win for a compiler lives only in the add-on: the search's sources, `variants.rs` and `addon/variants.rs`, name no compiler, and no file under `crates/reprobit/src` names the `mwcc-search` add-on. The catalog pins its `init.lua` by SHA-256 like every add-on, which the catalog tests check.

Given those source files
When they are searched for `mwcc`, `CodeWarrior`, `Metrowerks` and `PS2`
Then none matches
