# Locate

Retail binaries link vendor library code (console SDKs, C runtimes) from archives the
project can obtain, and that code is verified against its original objects rather than
decompiled. `rbit locate` finds where each library function sits in a binary, so progress can
count library code apart from decompiled code.

## LOCATE-1 A Function Placed Once Is Found

A library function whose bytes appear at exactly one place in the binary's code, with relocated fields ignored, is reported `found` at that address.

Given an archive member defining `_load`, whose relocated operand the linker filled in
When `rbit locate` runs on a binary holding that code at address 4
Then `_load` is `found` at address 4

## LOCATE-2 Linked Members

A member counts as `linked` only when every function it defines is `found`.

Given members `a.obj` with both functions in the binary and `b.obj` whose function is not
When `rbit locate --all` runs
Then `a.obj` is linked, `b.obj` is not, its function is `absent`, and the summary counts 1 linked

## LOCATE-3 Ambiguous Places

A function whose bytes appear at more than one place is reported `ambiguous` with its number of places, never `found`.

Given a member defining `_zero`, whose bytes the binary holds twice
When `rbit locate` runs
Then `_zero` is `ambiguous` with 2 places and its member is not linked

## LOCATE-4 Shared Places

A place where functions of several members are found stays `found` only for the one claimant whose member has every other function found, and is `ambiguous` for the rest.

Given `p.obj` with all its functions in the binary and `q.obj` whose other function is absent, both holding the same bytes once
When `rbit locate` runs
Then the `p.obj` function is `found`, the `q.obj` one is `ambiguous` and lists `p.obj` in `shared`

Given two one-function members `x.obj` and `y.obj` with the same bytes, placed once
When `rbit locate` runs
Then both functions are `ambiguous` and neither member is linked

## LOCATE-5 Unplaced Members Are Counted, Not Listed

Without `--all`, a member with no function `found` or `ambiguous` is left out of `members` and counted under `unplaced`, and a listed member gives its absent functions as a count.

Given members `a.obj` with both functions in the binary and `b.obj` whose function is not
When `rbit locate` runs without `--all`
Then `members` holds `a.obj` and not `b.obj`, and `unplaced` is 1

Given member `q.obj` with one function found and one absent
When `rbit locate` runs without `--all`
Then `q.obj` lists only the found function and has `absent` 1

## LOCATE-6 Microsoft Archive Names

A Microsoft `.lib` names long members through a `//` table whose entries end in a NUL, after two `/` linker members; each such member is read under its full name.

Given a `.lib` with two linker members, a `//` table of two NUL-ended names, and members `/0` and `/N` naming its second entry
When `rbit locate --all` runs
Then both members are listed under their full names

## LOCATE-7 Copies Of One Member Count Once

Members that define the same functions with the same bytes, relocated fields ignored, as when archives of several SDK versions hold one member, are copies of one piece of code, so at a place they claim the earliest archive's copy is `found` and each later copy is `ambiguous` and lists it in `shared`.

Given two archives that each hold `a.obj` defining `_one`, and a binary holding that code once
When `rbit locate` runs on the binary and both archives
Then `_one` of the first `a.obj` is `found` and its member linked, the second is `ambiguous` and not linked, and the summary counts 1 linked

## LOCATE-8 Neighbours Place A Short Function

A function whose bytes appear at several places is `found` at the one place that lies where a uniquely `found` function of the same member and section puts it.

Given a member defining `_one` and, right after it, `_zero`, whose bytes appear twice in the binary, once right after `_one`'s code
When `rbit locate` runs
Then `_zero` is `found` right after `_one` and the member is linked

Given the same member and a binary where `_zero`'s bytes appear twice, neither right after `_one`
When `rbit locate` runs
Then `_zero` is `ambiguous` with 2 places

## LOCATE-13 Stripped Members Count Beside Linked

A linker that drops unused functions leaves a member with some functions found and the rest absent from the binary, so it is never `linked`, which means every function found. Such a member is `stripped`: at least one function `found`, none `ambiguous`, every other function absent. `linked` keeps its meaning; a member is never both. The summary counts `stripped` members beside `linked`, and a member lists `stripped` in the JSON only when it is.

Given a member defining `_q` and `_z`, a binary holding `_q` once and not `_z`, and a member defining `_one` that the binary holds twice
When `rbit locate` runs
Then the first member is `stripped` and not `linked`, the second is neither, and the summary counts 1 stripped and 0 linked

## LOCATE-12 Copies Of One Function Count Once

Archives of several SDK versions hold versions of one member that differ in other functions. A function with the same name and the same bytes, relocated fields ignored, is one piece of code in each, so at a place they claim the earliest archive's function is the claimant and each later copy is `ambiguous` and lists it in `shared`, however the members around it differ.

Given two archives holding `a.obj` defining `_one` and a function the binary lacks, a different one in each, and a binary holding `_one` once
When `rbit locate` runs on the binary and both archives
Then `_one` of the first `a.obj` is `found` at its address, and the second `a.obj`'s `_one` is `ambiguous` and lists `a.obj:_one` in `shared`

## LOCATE-11 Neighbours In Later Sections Place A Short Function

An object may hold each function in a section of its own, all of one name; a linker lays such sections out in the object's order, each at its own alignment. So a function whose bytes appear at several places is also `found` at the one place that lies where a uniquely `found` function of the same member, in an earlier section of that name, puts it when the sections between them are laid out that way.

Given a member defining `_one` in one `.text` section of alignment 4 and `_zero` in a second `.text` section of alignment 4, and a binary where `_zero`'s bytes appear twice, once at the next multiple of 4 after `_one`'s code and once elsewhere
When `rbit locate` runs
Then `_zero` is `found` at the first and the member is linked

Given the same member and a binary where neither copy of `_zero` lies at that multiple of 4
When `rbit locate` runs
Then `_zero` is `ambiguous` with 2 places

## LOCATE-9 The Binary's Symbols Settle A Name

When the binary names functions, a symbol equal to the library function's name at one of its places, and at no other, settles it and the function is `found` there, and the same symbol decides a place several members claim for the claimants whose function it names.

Given a member defining `_zero` whose bytes appear twice in a binary that names a function `_zero` at the second
When `rbit locate` runs
Then `_zero` is `found` at the second place

Given members `x.obj` defining `_x` and `y.obj` defining `_y` with the same bytes, placed once, where the binary names the place `_y`
When `rbit locate` runs
Then `_y` is `found`, `_x` is `ambiguous` and lists `y.obj` in `shared`

## LOCATE-10 MIPS Relocations Mask Only Their Field

A relocated MIPS instruction of a library function is masked only in the bits its relocation patches (SCORE-11), so a place with another opcode is not a place.

Given a member whose function is a `lw` with a relocated offset
When `rbit locate` runs on a binary holding that code with the offset filled in, and on one holding `sw` there
Then the first is `found` and the second `absent`
