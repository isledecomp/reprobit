---
name: reprobit-coordinate
description: Lead a matching decompilation with workers: small jobs first, one file each, capped time and size, then verify and commit each hand-back. Use when splitting matching work across agents.
license: LGPL-3.0-only
---

# Coordinate Matching Work

These rules come from a PS2 decompilation run by agents. Draft jobs of 4 low-difference
functions in one file took 10 to 15 minutes and matched most of them. Whole-function writes
of large functions took 2 to 4.5 hours and matched none, because nothing capped their time.

## Queue

1. `rbit --json triage` lists unmatched functions in that order: twins, near misses, then
   the rest by `distance`, each with `budget.left`. Without reference objects, list them by
   size and, for drafts, their last `DIFF N`.
2. Fill the queue with drafts that have the lowest `N` first, then small free functions.
   Give each worker the id from `rbit --json claim --name F` and the `reprobit-match`
   skill; claims never collide, and a claim that runs past `--timeout` frees its function.
3. A job is one source file and 1 to 4 functions in it.
4. Functions over 0x400 bytes go to the strongest model you have, or get split into parts.
5. Drafts that stayed at the same `N` after a job go to the permuter
   (`rbit permute`) instead of another worker. A worker's `submit` that ends in `stop`
   names the route in `next`: `permute` for a near miss, `escalate` for a stronger model,
   and `best.source` is the draft to start from.
6. Before writing a function, look for a matched one with the same instructions apart from
   addresses (a twin). Copy its source and score; twins are the cheapest matches.

## Workers

- At most 3 workers at once. Each owns only the files its job names.
- A queue of one job runs faster without a worker: do it yourself, because a worker first
  re-reads what you already hold.
- Give each worker a self-contained brief: file, addresses, symbols, the compile step, the
  scorer command, and the report format. A worker does not see your conversation, so the brief
  holds everything it needs.
- Cap a worker at 30 minutes and about 100,000 tokens of context. When the cap passes, keep
  its best compiling draft with a note and close the job.
- Header and shared-type changes stay with you; make them between jobs, because a parallel
  edit breaks every worker's build.

## Models

A worker runs on the model its harness's agent file pins: on Claude Code, Sonnet for matcher
and writer, Opus for heavy and Haiku for scout. Only a worker whose agent file pins no model
runs on the lead's model; see "When the Model Steps Apply" in reprobit-setup. When the user
keeps a role map, read it and pass its model with each spawn:

1. `reprobit.agents.toml` in the project, then
2. `agents.toml` in the ReproBit home, the directory `rbit tool home` prints.

Keys are roles (`scout`, `matcher`, `writer`, `heavy`) with `model` and `effort`. A role the
file leaves out keeps its agent file's pin, or the lead's model where there is none. Spawn a
model priced over $20 per million output tokens, such as GPT-6.2 Astra or Claude Fable 5.2,
only when its role says `opt-in = true`; without that, run the role on its pinned or the
lead's model and tell the user.

## Each Hand-Back

1. Check the worker's file: compiles, no stray edits, line count sane.
2. Run `rbit --json score --regressions` after the build. It exits 1 when a function that
   matched before stopped matching, which a header edit does silently in any includer, and
   marks each one `regressed`. Fix those before taking the next job. Commit
   `reprobit.matched` with the slice, so every worker checks against the same record.
3. Run the full build and `rbit --json verify`.
4. Commit one small slice with explicit paths. Add an `Assisted-by:` trailer naming the agent,
   because many projects require AI-written code to be labelled.
5. Record any new source idiom the worker found in the project's idiom notes.
6. Take the next job.

## Upstream

Before proposing a pull request to a community project, read its contribution rules. Some
decompilations refuse AI-written code; then keep the work local and tell the user.

## Quota

- On a $20 plan, run 1 worker at a time on the cheaper model and keep the lead's own context
  small; on higher plans raise to 3.
- Workers on a cheap model handle drafts with low `N` and functions under 0x400 bytes.
  Escalate a function to the strong model after one cheap job left it unchanged, with a
  new claim that raises its limits: `rbit claim --name F --attempts 40 --stall 12`.

## Progress

Report matched functions and bytes against the total, game code apart from library code
that came from original library objects.

- `rbit --json locate <binary> <archive or object>...` finds each library function in the
  binary with relocated fields masked. Each one is `found` at an address, `ambiguous`, or
  `absent`, and a member is `linked` when all its functions are found.
- Take the functions of linked members off the decompilation queue: link those objects
  instead.
- An `ambiguous` function shares its bytes with another place or member, as a `w` variant
  does with its base function. Confirm it from a call site, or decompile it.
