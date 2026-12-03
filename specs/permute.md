# Permute

`rbit permute` runs decomp-permuter on one function of a compile step, behind a gate that
lets only near misses through: the permuter shuffles C that is already close, and on a
function far from its reference it burns hours without converging. The permuter compiles
each candidate through `rbit`, so the step's compiler, flags and runner are the build's own.
Its scores are hints: a candidate counts as found only when `rbit` rebuilds it and the
function's bytes equal the reference.

## PERMUTE-1 Only a Near Miss Is Permuted

`rbit permute` compiles the step as it is, and refuses a function that is not a near miss with `stop` `gate` and no permuter run, unless `--force` is given.

Given a step whose function differs from its reference in every instruction
When `rbit permute --step compile.main --symbol _f` runs
Then it exits 1 with `stop` `gate`, `near` false and `tried` 0
And with `--force` the permuter runs

Given a step whose function already matches its reference
When `rbit permute` runs
Then it exits 0 with `already_matches` true and `tried` 0

## PERMUTE-2 A Candidate Counts Only When It Rebuilds to the Reference

The permuter's candidates are compiled through the step with the candidate in place of the step's source, and a zero-score output is `found` only when that rebuild's function equals the reference function.

Given a near miss, and a permuter that writes a zero-score `source.c` whose rebuild matches
When `rbit permute` runs
Then it exits 0 with `found` naming that `source.c`, `stop` null and `tried` above 0

Given a near miss, and a permuter that writes a zero-score `source.c` whose rebuild does not match
When `rbit permute` runs
Then it exits 1 with `found` null and `stop` `exhausted`

## PERMUTE-3 The Permuter Stops on Its Limits

`rbit permute` counts each compile the permuter runs as an attempt, stops the permuter on the shared `--limit`, `--stall` and `--timeout`, and reports the typed `stop`.

Given a near miss, and a permuter that compiles forever without output
When `rbit permute --limit 2` runs
Then it exits 1 with `stop` `budget` and `tried` at least 3
And with `--stall 2` it exits 1 with `stop` `stall`, and with `--timeout 0` with `stop` `timeout`

Given a near miss, and a permuter whose background child writes to its directory
When `rbit permute --limit 2` stops it
Then that child has stopped too, and the directory no longer changes
