# Flags

`rbit flags` sweeps a compile step's flags one change at a time: it drops each flag the step
passes, then adds each candidate flag, and reports the single change that makes one function
match. One change per trial keeps the cause of a match known, as agents tuning several flags
at once cannot tell which flag helped. A flag changes every function the step compiles, so
it is saved only with `--accept`, after the whole unit is checked (`specs/accept.md`).

## FLAGS-1 One Flag at a Time

`rbit flags` compiles the step once as it is and once per single change, removals first, and reports the first change that makes the function match as `found`, `{"remove": flag}` or `{"add": flag}`.

Given a step whose function matches only when the compiler gets `-O2`
When `rbit flags --step compile.main --symbol _f --flag -O1 --flag -O2` runs
Then it exits 0 with `found` `{"add": "-O2"}` after 3 trials

Given a step that passes `-g`, whose function matches only without it
When `rbit flags --step compile.main --symbol _f --flag -O1` runs
Then it exits 0 with `found` `{"remove": "-g"}`

## FLAGS-2 The Sweep Stops on Its Limits

The sweep stops with the typed `stop` grind uses, `budget`, `stall`, `timeout` or `exhausted`, under `--limit` changes, `--stall` and `--timeout` seconds that a lead raises.

Given a step whose function matches only with `-O2`, and candidates `-O1`, `-O3`, `-O2` in that order
When `rbit flags --limit 2` runs
Then it exits 1 after 3 trials with `stop` `budget`
And with `--stall 1` it exits 1 after 2 trials with `stop` `stall`, and with `--timeout 0` after 1 trial with `stop` `timeout`

## FLAGS-3 Every Trial Is Reported, None Is Saved

Each trial is listed with its change and its distance, a trial the compiler rejects carries its error and the sweep goes on, and without `--accept` `reprobit.toml` is left as it was.

Given a step whose compiler fails on `-bad`, and whose function matches only with `-O2`
When `rbit flags --flag -bad --flag -O2` runs
Then it exits 0 with `found` `{"add": "-O2"}` and 3 trials, the second carrying an `error`
And `reprobit.toml` is unchanged

## FLAGS-4 The Compiler's Catalog Entry Lists the Candidates

The engine holds no flag spellings. `rbit flags` adds the candidates in this order: the `--flag` values from the command line, else the `flags` list of the step compiler's catalog entry, else none. A compiler entry that lists no `flags` leaves the sweep with removals only.

Given a step whose function matches only with `-O2`, and a compiler whose catalog entry has `flags = ["-O1", "-O2"]`
When `rbit flags --step compile.main --symbol _f` runs
Then it exits 0 with `found` `{"add": "-O2"}` after 3 trials
And with `--flag -O2` it exits 0 after 2 trials, as `--flag` replaces the catalog list

Given the same step and a compiler whose entry lists no `flags`
When `rbit flags --step compile.main --symbol _f` runs
Then it exits 1 after 1 trial with `stop` `exhausted`
