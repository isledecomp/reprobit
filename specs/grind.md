# Grind

`rbit grind` searches compiler states, such as declaration-only preludes and register renames,
until one function's bytes match the same function in a reference object.

## GRIND-1 The Step's Reference Object Is the Default

With no `--reference-object`, grind compares against the `reference-object` the step names, so a project set up for `rbit score` needs no path repeated.

Given a compile step that names `reference-object = "reference/main.obj"`
When `rbit grind --step <step> --symbol <function>` runs without `--reference-object`
Then it searches against `reference/main.obj` and finds the same match as with the flag

Given a compile step that names no `reference-object`
When `rbit grind` runs without `--reference-object`
Then it exits 2 with a `usage` error that names the step

## GRIND-2 Grind Stops at Its Budget

Grind compiles at most `--limit` candidates past the current one, 64 by default, then stops with the typed reason `budget` in its JSON `stop` field.

Given a step whose function no `forward` prelude makes match
When `rbit grind --family forward --limit 3` runs
Then it exits 1 having tried 4 candidates
And its JSON `stop` is `budget`

## GRIND-3 Grind Stops a Stalled Search

Grind stops with `stall` once `--stall` candidates in a row, 32 by default, failed to lower the best instruction distance, and a lead raises the stall with the flag.

Given a step whose function every candidate leaves at the same distance
When `rbit grind --family forward --limit 10 --stall 2` runs
Then it exits 1 having tried 3 candidates, with `stop` `stall`
And with `--stall 5 --limit 3` it tries 4 candidates and stops with `budget`

## GRIND-4 Grind Stops at Its Timeout

Grind stops with `timeout` after the candidate that finishes past `--timeout` seconds, 600 by default.

Given a step whose function no `forward` prelude makes match
When `rbit grind --family forward --timeout 0` runs
Then it exits 1 having tried 1 candidate, with `stop` `timeout`

## GRIND-5 A Search With Nothing Left Says So

Grind that runs out of candidates before any limit stops with `exhausted`, and a match carries no `stop`.

Given a step whose function does not match, and a family that yields no candidate
When `rbit grind --family none` runs
Then it exits 1 having tried 1 candidate, with `stop` `exhausted`

Given a step whose function matches after a register rename
When `rbit grind --family registers` runs
Then it exits 0 and its JSON `stop` is null
