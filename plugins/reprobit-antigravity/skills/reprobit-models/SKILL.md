---
name: reprobit-models
description: Pick a model for each ReproBit role from the models this harness can reach. List them, trial the shortlist on the user's own functions, and write the winners to reprobit.agents.toml.
license: LGPL-3.0-only
compatibility: Needs rbit, python3 and a harness with a headless mode, such as pi, Antigravity or Codex.
---

# Pick Models for Each Role

A model list says what a harness can reach; only a trial says what matches functions. This
skill turns the models this user can reach into a role map backed by runs on their project.

## When It Applies

- Claude Code: skip. Its agents ship pinned to Claude models, and it serves no others.
- Codex: its roles ship pinned to GPT models. Run the Models step only to pick the lead's
  profile: `codex debug models` lists what this account serves, and a lead model it omits
  fails every spawn.
- Any other harness (pi, Antigravity, OpenCode and others) reaches many vendors' models:
  run every step.
- Antigravity's agent files take only `inherit`, `flash` or `pro`, while `agy models` also
  lists other vendors' models. Trial those as the lead (`agy --model`); a role they win runs
  as `inherit`.
- Rerun after the harness adds models, the plan changes, or a role stalls more than it did.

## Models

List what this harness reaches, and keep only that list:

| Harness | List | Headless run |
| --- | --- | --- |
| pi | `pi --list-models` | `pi -p --no-session --model <provider>/<id>:<thinking> "<brief>"` |
| Antigravity | `agy models` | `agy --model <id> --print-timeout 30m -p "<brief>"` |
| Codex | `codex debug models` | `codex exec --ephemeral -m <id> -c model_reasoning_effort=<effort> "<brief>"` |

Put the brief last: `agy -p` takes the next word as its prompt. For another harness, find its
list and headless commands in its `--help`. An id the list
omits fails at spawn time, whatever a vendor page says.

## Shortlist

Pick at most 3 candidates per role, newest generation first:

- `scout`: the cheapest models that follow tool output.
- `matcher` and `writer`: mid-price coding models.
- `heavy`: the strongest model the plan serves.

Prefer one vendor's family across roles when it covers them, since prompts tuned for one
model carry over to its siblings.

## Trial

Trials spend the user's quota. Before the first one, tell the user the count (candidates
times functions) and the cap per trial, and start once they agree.

1. Pick 3 functions from `rbit --json status`: drafts with a known `DIFF N` under 0x400
   bytes; add one over 0x400 bytes for `heavy`.
2. For each candidate, give each function its own git worktree at the same commit, so trials
   start from the same source and cannot collide.
3. Run the headless command with the `reprobit-match` skill's brief and budget: 25 builds,
   stop after 8 attempts without a lower `N`, and `timeout 1800`.
4. Record the final `N`, MATCH or not, builds used and minutes, as one JSON line per trial in
   `.reprobit/logs/models.jsonl` with the date, harness, model and effort.
5. Score the `scout` by asking it to list the 5 smallest unmatched functions; compare its
   answer with `rbit --json status`. Every wrong address fails it.
6. Remove the trial worktrees. Keep no trial source unless it matched; then verify it with
   `rbit --json verify` and commit it as ordinary work.

## Choose

Per role, take the model with the most matches, then the lowest summed `N`, then the fewest
minutes. A model that broke the build, edited files outside its job, or ignored the budget
loses the role whatever it scored.

## Write

Write `reprobit.agents.toml` in the project, which `reprobit-coordinate` reads:

```toml
# Chosen by reprobit-models on 2026-12-01 in pi; trials in .reprobit/logs/models.jsonl.
[matcher]
model = "<id from the list>"
effort = "medium"
```

Give each role a comment with its trial result, such as `# 2 of 3 MATCH, N 14 -> 0`. Report
the table of trials to the user, and name each role left on the lead's model because no
candidate beat it.
