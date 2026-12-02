# Work

A lead agent hands functions to cheap workers. `rbit triage` picks which functions are worth a
worker's time next, the cheapest wins first, and keeps each function inside an attempt budget,
since per-run match rates fall with each run on the same function (rac1-decomp).

Every attempt at a function is a line of `.reprobit/work/attempts.jsonl`, a JSON object
carrying at least `unit` and `name`. `rbit clean` without `--all` keeps it.

## TRIAGE-1 The Next Functions, Cheapest First

`rbit triage` lists every graded function that does not match, each with a `reason`: `twin` when a matched function shares its reference shape, then `near` when its `distance` is at most a tenth of its `max_distance` (or, without a distance, 90% of its bytes agree), then `different`, then `missing`; within a reason the smaller `distance` comes first.

Given a built unit with `_kept` matching, `_dup` missing with `_kept` as its twin, `_near` differing in one immediate, `_far` differing in its instructions, and `_gone` missing with no twin
When `rbit triage` runs
Then it lists `_dup` as `twin`, `_near` as `near`, `_far` as `different` and `_gone` as `missing`, in that order, and not `_kept`

## TRIAGE-2 The Budget Left

Each listed function carries `budget` with `attempts` logged for it, its `limit` of 25, and `left`; a function with no attempts left is not listed and counts under `stopped`.

Given the attempts log holds 3 attempts at `_near` and 25 at `_far`
When `rbit triage` runs
Then `_near` carries `budget` `{attempts: 3, limit: 25, left: 22}`, `_far` is not listed, and `stopped` is 1

## TRIAGE-3 Triage Only Reads

`rbit triage` writes no record of matches, so a lead can run it at any time.

Given a built unit with a matching function and no `reprobit.matched`
When `rbit triage` runs
Then `reprobit.matched` still does not exist

## TRIAGE-4 A Short List

`rbit triage --limit N` lists the first N functions and counts all of them under `total`.

Given four functions that do not match
When `rbit triage --limit 2` runs
Then it lists the first two and `total` is 4
