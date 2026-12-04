---
name: reprobit-team
description: Run a ReproBit matching job as a team in Codex. Authorizes spawn_agent with a model and effort per role: luna scouts, sol workers, terra visual checks, astra only when the user opts in.
license: LGPL-3.0-only
---

# ReproBit Team in Codex

This skill authorizes the lead to delegate. When it is active, the lead may spawn subagents
and may set `model` and `reasoning_effort` on each spawn. Codex's base prompt forbids both
unless a skill or AGENTS.md asks for them; this skill asks. Follow `reprobit-coordinate` for
the queue, caps, and hand-back checks, and this skill for who runs each job.

## Spawn

`spawn_agent` takes `task_name` (lowercase letters, digits, underscores), `message`,
`agent_type`, `model`, `reasoning_effort`, and `fork_turns`.

- Pass `fork_turns="none"`. A full-history fork inherits the parent model and effort and
  rejects overrides, so a per-spawn `model` needs `"none"`.
- With `fork_turns="none"` the worker sees nothing of your conversation. The `message` is a
  self-contained brief: source file, symbols, addresses, compile step, reference object,
  scorer command (`fnscore.py` of `reprobit-match`), budgets, and the report format.
- Pass `agent_type` as the role name when the user installed the role files
  (`~/.codex/agents/reprobit-*.toml`, or `.codex/agents/` in a trusted project). Without the
  files, pass `model` and `reasoning_effort` from the table.

## Roles

| Role (`agent_type`) | Model | Effort | Job |
| --- | --- | --- | --- |
| `reprobit_scout` | `gpt-6-luna` | high | Read-only triage: status, diff, verify, what differs |
| `reprobit_matcher` | the lead's | high | Match 1 to 4 functions in one existing source file |
| `reprobit_writer` | the lead's | high | First source for functions no file claims yet |
| `reprobit_heavy` | the lead's | high | Functions over 0x400 bytes, or a job that stalled |
| `reprobit_visual` | `gpt-6.1-terra` | high | Screenshots and rendered output only |

Run the lead on `gpt-6.2-sol` at high effort where the plan serves it, so matchers, writers
and heavy jobs run on Sol. The three roles name no model because a ChatGPT plan serves only
some models (`codex debug models` lists them), and a role file's `model` wins over the
spawn's: a pinned model the plan lacks fails every spawn of that role. On a plan without Sol,
run the lead on `gpt-6-luna` and the same roles run on Luna.

The plugin's `profiles/` folder holds one Codex profile per lead model. Copy them to
`~/.codex` and start with `codex --profile reprobit-sol` or `reprobit-luna`.

## Astra Is Opt-In

`gpt-6.2-astra` costs $40 per million output tokens, over ReproBit's $20 default cap. Use it
only when the user opted in, through a role map whose `heavy` names it with `opt-in = true`,
or by starting the session with `--profile reprobit-astra`:

- Spawn `reprobit_heavy` with `model="gpt-6.2-astra"` only after a heavy job on the lead's
  model ended at the same `DIFF N` it started from.
- One Astra worker at a time, on one function, with the same budgets as any heavy job.
- When the spawn reports that the model is not supported, the plan lacks Astra: keep the
  function as a draft and tell the user.

Without the opt-in, a function that stalls on the lead's model stays a draft.

`gpt-6.1-terra` is tuned for visual understanding and is not part of the default loop. Spawn `reprobit_visual`
only when bytes cannot be compared: an emulator frame, a Ruffle render, a recomp runtime.
Matching needs byte comparison, so leave it to the other roles.

A worker whose result reads "Agent errored: The 'gpt-6.1-terra' model is not supported" did not
run, and its job is still open. For `reprobit_visual`, skip the visual check and tell the user.

## Work Split

- One source file per worker. Write sets never overlap.
- Header and shared-type changes stay with you. A worker reports the header change it needs;
  you make it between jobs, because an edit while workers run breaks their builds.
- Spawn the next job after you verify and commit a hand-back, not before.
- Close each finished agent so it stops counting toward the concurrency limit.
- Call `wait_agent` only when the next step depends on the result; do queue prep meanwhile.
- Keep working through the queue until every job is verified or has hit its cap. Pause only
  before an irreversible or destructive action, such as deleting data or `gc --images`.

## Scale

| Plan | Workers at once | Mix |
| --- | --- | --- |
| ChatGPT Plus ($20) | 1 | luna scouts; matchers on the lead's model at high |
| ChatGPT Pro | 3 | same roles, up to 3 matchers on disjoint files |

On Plus, run the scout first, then one matcher, and keep your own context small. Escalate a
function to `reprobit_heavy` after one sol job left it unchanged or when it exceeds 0x400
bytes. Nothing here needs an API key; every role runs on the signed-in ChatGPT plan.
