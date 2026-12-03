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

## WORK-1 A Claim Carries the Function's Context

`rbit claim` takes the first function triage lists that no live claim holds, or the one `--unit` and `--name` give, and returns its `claim` id with the context a worker needs: the unit's `source` file, the reference `assembly`, the symbols it relocates as `data`, the reference functions that relocate it as `callers`, its `twin` with the twin's `source`, its earlier `attempts`, and its `budget`.

Given a unit whose reference `_caller` loads `_near`, `_gone` loads `_a`, and `_dup` has the matched twin `_kept`
When `rbit claim --name _near`, `rbit claim --name _gone` and `rbit claim --name _dup` run
Then `_near` lists `_caller` under `callers` and `assembly` lines, `_gone` lists `_a` under `data`, and `_dup` carries `twin` naming `_kept` with source `main.c`

## WORK-2 Parallel Claims Never Collide

A claim is a file created only if absent, so of workers claiming at once each function goes to one, and a worker that finds none left gets `claim: null`.

Given three functions to claim
When six `rbit claim` processes run at once
Then three return claims on three different functions and three return `claim: null`

## WORK-3 A Submission Gets a Typed Verdict

`rbit submit --claim ID --source FILE` compiles FILE as the unit's source in a stage of the claim's own, without touching the project's source, logs the attempt, and returns `verdict`: `exact`, `reloc`, `near` or `different` with `distance` and `max_distance`, `missing` when the object lacks the function, or `error` with the compiler's message; a match closes the claim.

Given a claim on `_near`
When a source that builds `_near` one immediate off, then one that builds it exactly, is submitted
Then the first verdict is `near` with `distance` 1, the second is `exact`, the log holds 2 attempts, and the project's source is unchanged

## WORK-4 A Submission Past a Limit Stops

A submission compiles nothing and returns `verdict: stop` with `reason` `budget` once the function has used its attempts, `stall` once 8 attempts in a row did not lower its best distance, or `timeout` once its claim expired, and the claim closes.

Given a function whose log holds 25 attempts
When a source is submitted for it
Then the verdict is `stop` with reason `budget`

Given a claim taken with `--timeout 0`
When a source is submitted for it
Then the verdict is `stop` with reason `timeout`

Given a function whose log holds distance 5 and then 8 attempts of distance 5 or more
When a source is submitted for it
Then the verdict is `stop` with reason `stall`

## WORK-5 A Repeated Source Is Not Rebuilt

A source whose SHA-256 the function's log already holds returns `verdict: repeat` and uses no attempt.

Given a source submitted once for a function
When it is submitted again
Then the verdict is `repeat` and the log still holds 1 attempt

## WORK-6 The Loop Over MCP

The MCP server serves `triage`, `claim` and `submit`, each replying with the JSON its command prints.

Given a built unit with `_near` one immediate off
When an MCP session calls `claim` with `name` `_near`, and another calls `submit` with that claim and a source that builds it exactly
Then the claim reply names `_near` and the submit reply's `verdict` is `exact`

## WORK-7 A Stop Names the Next Route

A `stop` verdict carries `next`, `permute` when the function's best logged attempt was a near miss and `escalate`, a hand-off to a stronger model, otherwise, and `best` with that attempt's `distance` and its saved `source`, so the next worker starts from the best draft.

Given a function with 24 logged attempts, each closer than the last, and a submission that builds it one immediate off
When another source is submitted for it
Then the verdict is `stop` with `next` `permute`, `best.distance` 1, and `best.source` a file holding the near-miss source

Given a function whose 25 logged attempts were all `different` at distance 50 or more
When a source is submitted for it
Then the verdict is `stop` with `next` `escalate` and `best.distance` 50

## WORK-8 A Lead Raises a Claim's Limits

`rbit claim --attempts N --stall M` gives the claim those limits in place of 25 and 8, so a lead hands a stopped function to a stronger model with more room, and the claim's `budget` reports them.

Given a function with 25 logged attempts, each closer than the last
When `rbit claim --name _near --attempts 30` runs and a source that builds it exactly is submitted
Then the claim's `budget` is `{attempts: 25, limit: 30, left: 5}` and the verdict is `exact`

Given a function whose log stalled for 8 attempts
When `rbit claim --name _near --stall 20` runs and a source that builds it exactly is submitted
Then the verdict is `exact`

## WORK-9 A Submission Grades the Whole Unit

A unit's functions are graded together, since one function's code can change with the rest of the source. `rbit submit` grades every function of the claimed function's unit from the one compile, against the unit's reference object, or reference binary and symbols, and reports `others` beside the claimed function's verdict: `broken` and `fixed`, the names of the other functions whose grade changed versus the unit's current build (matched before and not now, and not matched before and matched now), with `broken_count` and `fixed_count`. A unit with no current build has no `others`. A claimed function that matches while another matched function broke gets `verdict` `broke`, not `exact` or `reloc`, with `claimed` naming its grade, and its claim stays open; the text output says `BROKE` and lists the names.

Given a unit built with `_kept` matching and `_dup` missing, and a claim on `_near`
When a source that builds `_near` exactly, `_kept` differently and `_dup` as the reference is submitted
Then the verdict is `broke` with `claimed` `exact`, `others.broken` is `["_kept"]`, `others.fixed` is `["_dup"]`, both counts are 1, the text says `BROKE`, and the claim is still open

Given the same unit
When a source that builds `_near` exactly and `_kept` as the reference is submitted
Then the verdict is `exact`, `others.broken_count` is 0, and the claim closes

## WORK-10 A Submission Compiles at a Tree Path

`rbit submit --as PATH` stages the submitted source at the project-relative `PATH` in the claim's stage, in place of the file at `PATH`, so the compile command sees the source at that path; without `--as` it replaces the step's own source, as before. The real tree is never written. `PATH` may not be absolute, climb out of the project with `..`, or name a target's reference. A source already submitted for `PATH` is a `repeat`; the same bytes submitted for another path, or none, are not.

Given a step that compiles `main.c` and reads `lib/part.obj`, where `lib/part.obj` builds `_near` wrongly
When a source that builds `_near` exactly is submitted with `--as lib/part.obj`
Then the verdict is `exact`, and `lib/part.obj` and `main.c` in the project hold their earlier bytes

Given the same source submitted without `--as`
Then the verdict is not `exact`

Given `--as ../escape.c` or an absolute path
When a source is submitted
Then `rbit` exits with a usage error and compiles nothing

## WORK-11 A Scratch Build Leaves the Header Scan Alone

A compile of a submitted source adds nothing to the project's header scan and the step cache, and leaves no file in the project outside the state directory.

Given a built project whose steps are cached
When a source is submitted, with or without `--as`
Then the project's files outside the state directory are unchanged, the step cache holds the same entries, and the next `rbit build` restores every step from the cache
