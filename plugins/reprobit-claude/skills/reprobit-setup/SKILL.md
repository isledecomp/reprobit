---
name: reprobit-setup
description: Set up ReproBit for a project or globally: pick a model per role under the price cap, trial the shortlist, write the role map. Use on first install or when models or prices change.
license: LGPL-3.0-only
compatibility: Needs rbit, python3 and a harness with a headless mode, such as pi, Antigravity or Codex.
---

# Set Up ReproBit for This User

A model list says what a harness can reach; only a trial says what matches functions. This
skill turns the models this user can reach into a role map backed by runs on their project,
and writes it where they want it.

## Scope

Ask the user once, then keep the answer for the run:

| Scope | File | Reach |
| --- | --- | --- |
| Project | `reprobit.agents.toml` in the project root | This project; wins over the global file |
| Global | `agents.toml` in the directory `rbit tool home` prints | Every project without its own file |

A project file suits a team that commits its choices. The global file suits one user with one
plan across many projects. `reprobit-coordinate` reads the project file first, then the
global one.

## Project

Skip this for a global-only setup.

1. Run `rbit --json status`. With no `reprobit.toml`, run `rbit --json onboard <binary>`
   when the user has the binary, or `rbit init` otherwise, then follow the `reprobit` skill
   to describe the targets.
2. Run `rbit --json setup`, which installs the compiler and tools and pins them in
   `reprobit.lock`.
3. Use the CLI. Install the opt-in MCP plugin only when this harness cannot run a shell, since
   its tool schemas cost tokens every turn.

## When the Model Steps Apply

- Claude Code: skip them. Its agents ship pinned to Haiku, Sonnet and Opus 5.5, and it serves
  no other models. Write a role map only to opt in above the cap.
- Codex: its roles ship on GPT-6 models. Run the Models step only to pick the lead's profile:
  `codex debug models` lists what this account serves, and a lead model it omits fails every
  spawn.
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

## Price Cap

A default role costs at most $20 per million output tokens, and up to $15 is the normal range.
A model above $20, such as GPT-6.2 Astra or Claude Fable 5.2 at $40, goes on the shortlist
only when the user asks for it by name. Write it with `opt-in = true`. Take prices from the
vendor's page or the harness, and from ReproBit's `docs/models.md` when neither shows one. A
subscription harness spends plan quota rather than dollars, but the same ranking holds.

## Shortlist

Pick at most 3 candidates per role, newest generation first, all under the cap:

- `scout`: the cheapest models that follow tool output, such as GPT-6 Luna, Claude Haiku 5.5,
  Gemini 3.5 Flash-Lite, or DeepSeek or GLM Flash models.
- `matcher` and `writer`: mid-price coding models, such as GPT-6.2 Sol, Claude Sonnet 5.5,
  Gemini 4 Hydrogen, Kimi, Qwen or MiniMax.
- `heavy`: the strongest model under the cap that the plan serves, such as Claude Opus 5.5 or
  Gemini 4 Neon.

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

For a global setup with no project at hand, skip the trial. Write the shortlist's first
model per role, and mark each role `# untrialled`.

## Choose

Per role, take the model with the most matches, then the lowest summed `N`, then the fewest
minutes. A model that broke the build, edited files outside its job, or ignored the budget
loses the role whatever it scored.

## Write

Write the file the scope names:

```toml
# Chosen by reprobit-setup on 2026-12-01 in pi; trials in .reprobit/logs/models.jsonl.
[matcher]
model = "<id from the list>"
effort = "medium"

# Above the $20 cap, named by the user.
[heavy]
model = "<id from the list>"
effort = "high"
opt-in = true
```

Give each role a comment with its trial result, such as `# 2 of 3 MATCH, N 14 -> 0`. Report
the table of trials to the user, and name each role left on the lead's model because no
candidate beat it.
