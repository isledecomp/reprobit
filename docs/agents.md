# Agents

`rbit` is the interface. Every surface below runs the same commands and returns the same
JSON, so an agent's evidence is what a person would see.

## CLI

`rbit --json <command>` prints one JSON value on stdout; progress goes to stderr, and `-q`
silences it. Exit codes: 0 success, 1 a negative result (a mismatch, a status with work
left, a grind with no match), 2 an error, whose JSON is `{"error": "…"}`. A grind with no
match names why it stopped in `stop`: `budget`, `stall`, `timeout` or `exhausted`, and the
lead raises the matching `--limit`, `--stall` or `--timeout`. `rbit flags` and `rbit permute`
stop the same way. A call of an add-on's script that stops gives `addonbudget`, `memory` or
`addontimeout`, and the lead raises `--addon-budget` (instructions), `--addon-memory` (MiB) or
`--addon-timeout` (seconds) on `rbit grind`; the MCP `grind` tool takes the same names.

`--accept` on `rbit grind` and `rbit flags` rebuilds the step's whole unit with the change
and grades every function its reference object defines. It saves the change only when each
function that matched before still matches; otherwise it exits 1 with `accepted` false and
the lost functions in `regressed`.

`rbit permute --step S --symbol F` runs decomp-permuter only on a near miss; any other
function ends with `stop` `gate` until the lead passes `--force`. Each compile the permuter
runs counts against the limits, since its `compile.sh` builds through `rbit`. An output is
`found` only when `rbit` rebuilds it to the reference bytes, so a permuter score of 0 alone
proves nothing.

Workers run `rbit triage`, `rbit claim` and `rbit submit --claim ID --source FILE`.
`submit --as PATH` stages the source at the project-relative tree path `PATH`, in place of the
file there, so the compiler sees it at that path; the tree is never written, and the build is
never cached. A path outside the project is a usage error.
`submit` answers with a typed `verdict`: `exact`, `reloc`, `near` or `different` with
`distance`, `repeat`, `error`, `broke`, or `stop` once the claim's attempts, stall or time run out.
A unit's functions are graded together, so `submit` grades every function of the unit from
the one compile and reports `others`: `broken` and `fixed`, the other functions whose grade
changed versus the unit's current build, with `broken_count` and `fixed_count`. `broke` means
the claimed function matches (`claimed` names `exact` or `reloc`) but another matched function
did not, so it is not a pass and the claim stays open.
A `stop` names where the function goes next in `next`: `permute` when its best attempt was
a near miss, and `escalate`, a hand-off to a stronger model, otherwise. `best` gives that
attempt's `distance` and its kept `source`, so the next worker starts from it. The lead
raises a claim's limits with `rbit claim --attempts N --stall M --timeout SECONDS`.

A new project starts from the binary. `rbit scan BINARY` reads its format, debug records,
symbols, compiler names and source file names from ELF, PE, COFF, Mach-O, PS2 IRX, DOL/REL,
N64 and DS images; `--draft` adds a `reprobit.toml` naming the catalog compiler that matches.
`rbit onboard BINARY --dir D` writes that draft, the binary as the reference, a splat symbol
map, an m2ctx-style context file and the splat or dtk config the platform needs, and lists
what is left in `next`; `--split` runs the splitter under `--timeout`. `--template ID` starts
from a catalog template (`rbit tool list --kind template`) instead: its `reprobit.toml`
skeleton, with its compiler, `[[step]]` patterns and `[paths]`, replaces the drafted
compiler, and its notes are copied into the project. The `[[target]]` is written as a comment
when no step of the skeleton writes its artifact, because `rbit setup` refuses such a target;
uncomment it once a link step exists. See [specs/templates.md](../specs/templates.md).

`rbit` decodes instructions on every architecture `Isa::of` selects from an object: x86 (32-
and 64-bit, and 16-bit from MS-DOS OMF objects), MIPS with the PS1 GTE, PS2 R5900 and PSP
Allegrex, PowerPC (Gekko, Xenon, `AltiVec`), ARM, Thumb, AArch64 and SuperH. The N64 RSP is
MIPS microcode that no object format marks, so a step names it with `isa = "rsp"`, and an
add-on names it in `rbit.decode("rsp", bytes)`. An add-on re-encodes a decoded instruction on any of these
sets through `rbit.encode`, and writes bytes into a copy of a handle through `rbit.patch`; see
[Add-ons](addons.md).

`rbit --json demangle SYMBOL…` reads each name as CodeWarrior, then MSVC, then Itanium. Each
entry has `symbol`, `mangled`, `scheme` (`codewarrior`, `msvc` or `itanium`), `demangled`,
`class`, `method`, `params`, `const`, `static` and `virtual`; a name no scheme reads is
`mangled` false with `null` for the rest, and a flag its scheme leaves out is `null`.

`rbit --json tidy [DIR]` lists the project's mangled `extern "C"` declarations with the class and
method each stands for, in `externs` (`symbol`, `file`, `line`, `demangled`, `class`, `method`,
`kind`, `owners`, `calls`, and more), and writes nothing. `--accept` rewrites their calls into
C++, rebuilds with the step cache, and keeps an edit only when every function's grade and match
share equal the original's; otherwise it reports the edit `reverted` with the `changed` functions
and exits 0. `edits` then lists each with `status` `kept`, `reverted` or `skipped`. It skips
operators, nested and template classes, constructors on existing storage, `__dl__` forms,
`extern "C" { }` blocks, uses that are not calls, and classes with no body in the project, and a
project that does not build as it is stops the command.

Only `rbit verify` certifies a match. Its `progress` counts `verified` functions and
`verified_bytes`, and `matches.json` records each one's proof: unit, size, SHA-256 and step
`args`, beside the report's `rbit` version, `compiler` and `tools`. Where the bytes cannot
match, an add-on whose catalog entry sets `equivalent = true` may prove a `different`
function computes what its reference does, a check proved sound in Lean
(`proofs/ReproBit/Equivalence.lean`). The report lists it under `equivalent` and `progress`
counts it in `equivalent` and `equivalent_bytes`, never in `verified`.

## Skills

The skills live in [`plugins/reprobit/skills/`](../plugins/reprobit/skills) and use only
portable Agent Skills frontmatter, so any harness that reads Agent Skills can load them. Each
description stays within 200 characters.

| Skill | Job |
| --- | --- |
| `reprobit` | The loop: `scan`, `onboard`, `status`, `setup`, `build`, `diff`, `triage`, `claim`, `submit`, `grind`, `flags`, `permute`, `verify`, `demangle`, `tidy`, the decoders, and the tool catalog |
| `reprobit-match` | One function to a match: score with `scripts/fnscore.py` or `rbit submit`, one change per attempt, budgets |
| `reprobit-decompile` | First source for an unclaimed function from an m2c or Ghidra draft |
| `reprobit-coordinate` | A lead with workers: queue, briefs, caps, hand-back checks, AI-contribution rules |
| `reprobit-disk` | `rbit space` and `rbit gc` on small disks |
| `reprobit-setup` | Project or global setup: the project's tools, and a role map from the models the harness lists under the price cap, trialled on the user's functions |

`fnscore.py` prints `MATCH` (exit 0), `DIFF <symbol> N of M instructions differ` (exit 1),
an error (exit 2), or, with `--source FILE`, `REPEAT` (exit 3) when that exact source was
already scored, or `STOP <reason>` (exit 4) once the function's log holds `--budget` attempts
(25 by default) for `budget`, `--stall` attempts in a row (8) did not lower `N` for `stall`,
or `--timeout` seconds (3600) passed since its first timed attempt for `timeout`. The lead
raises the one limit the reason names. The match skill switches strategy after 3 attempts
without a lower `N`.

## Plugins

A plugin installs as one folder, so each harness plugin carries a copy of the skills.
`just plugins-sync` refreshes the copies from `plugins/reprobit/skills/`, and
`cargo test -p reprobit --test plugins` fails when a copy drifts, a description passes 200
characters, or a manifest names a missing path. Install one plugin per harness: the universal
and the harness plugin carry the same skills.

| Folder | Harness | Adds |
| --- | --- | --- |
| [`plugins/reprobit`](../plugins/reprobit) | Any | Skills, model-free agents, `agents.example.toml` |
| [`plugins/reprobit-claude`](../plugins/reprobit-claude) | Claude Code | Agents pinned to Haiku, Sonnet and Opus 5.5; `reprobit-team` skill; git guard hook |
| [`plugins/reprobit-codex`](../plugins/reprobit-codex) | Codex | `reprobit-team` skill that authorizes spawns; agent role files |
| [`plugins/reprobit-antigravity`](../plugins/reprobit-antigravity) | Antigravity | Gemini 4 agents, rules, `reprobit-team` skill, git guard hook |
| [`plugins/reprobit-pi`](../plugins/reprobit-pi) | pi | `rbit` tool, git and `reference/` guard, `/rbit-match` and `/rbit-disk` prompts |

Every guard blocks `git add` of a path under `reference/` or `.reprobit/` and of disc images
and ROM dumps (`.iso`, `.cue`, `.chd`, `.gcm`, `.rvz`, `.wia`, `.wbfs`, `.ciso`, `.gcz`,
`.mdf`, `.nsp`, `.xci`, `.z64`, `.n64`, `.v64`). It reads only the command text, so
`git add -A` and `git add .` rely on `.gitignore`; the Claude Code hook also asks git what
those would stage.

Nothing in the plugins needs an API key: each runs on the harness's own sign-in, which
includes the $20 plans (Claude Pro, ChatGPT Plus, Google AI Pro).

### Claude Code

```sh
claude plugin marketplace add xsyetopz/reprobit-next
claude plugin install reprobit-agents@reprobit
```

| Agent | Model | Effort | Job |
| --- | --- | --- | --- |
| `reprobit-agents:reprobit-scout` | Haiku 5.5 | high | Read-only triage; compacts before 100,000 tokens |
| `reprobit-agents:reprobit-matcher` | Sonnet 5.5 | medium | 1 to 4 functions in one file |
| `reprobit-agents:reprobit-writer` | Sonnet 5.5 | medium | First source for unclaimed functions |
| `reprobit-agents:reprobit-heavy` | Opus 5.5 | medium | Over 0x400 bytes, or a matcher left it unchanged |

On Claude Pro the lead runs 1 worker at a time; Max plans raise it to 3. The scout's
`autoCompactWindow: 100000` needs Claude Code v2.1.296 or later.

The agents name full model IDs (`claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`)
rather than aliases. Claude Code maps an ID to each provider's own name, while the `haiku`
and `sonnet` aliases resolve to the 4.5 models on Bedrock, Vertex, Foundry and Mantle.
Matcher and writer run at medium, the 5.5 models' default. The catalog's effort index for
Sonnet 5.5 is 1 at high, 1.87 at xhigh and 5.5 at max, so the long matching loops stay at
medium. Heavy runs Opus at medium too: Sonnet at high costs more per point of capability than
Opus at low or medium, so effort above medium buys less than the next model does.

### Codex

```sh
codex plugin marketplace add xsyetopz/reprobit-next
codex plugin add reprobit-codex@reprobit
cp plugins/reprobit-codex/agents/*.toml ~/.codex/agents/
```

Codex plugins carry skills and MCP servers but no agents, so the role files ship beside the
plugin; [`.codex/agents/`](../.codex/agents) holds the same files for this repository once
the project is trusted. The `reprobit-team` skill authorizes the lead to spawn workers and to
set `model` and `reasoning_effort`, which Codex's base prompt otherwise forbids, and spawns
with `fork_turns="none"` and a self-contained brief.

| Role | Model | Effort | Job |
| --- | --- | --- | --- |
| `reprobit_scout` | `gpt-6-luna` | high | Read-only triage |
| `reprobit_matcher` | the lead's | high | 1 to 4 functions in one file |
| `reprobit_writer` | the lead's | high | First source for unclaimed functions |
| `reprobit_heavy` | the lead's | high | Over 0x400 bytes, or stalled |
| `reprobit_visual` | `gpt-6.1-terra` | high | Screenshots and rendered output, where bytes cannot be compared |

Run the lead on `gpt-6.2-sol` at high effort so the matching roles run on Sol. The plugin's
[`profiles/`](../plugins/reprobit-codex/profiles) holds one Codex profile per lead model:
copy them to `~/.codex` and start with `codex --profile reprobit-sol`, `reprobit-luna` for a
plan without Sol, or the opt-in `reprobit-astra` for a session of functions Sol left stalled. Those roles name no model
because a ChatGPT plan serves only some models (`codex debug models` lists them) and a role
file's `model` wins over the spawn's: a ChatGPT account without Sol failed every spawn of a
role pinned to it, and the same role without a pin ran on the lead's `gpt-6-luna` at the
role's effort. Terra is priced high for coding work, so it stays out of the default loop.

`gpt-6.2-astra` costs $40 per million output tokens, over the $20 default cap. The lead spawns
`reprobit_heavy` with it only when the role map's `heavy` names it with `opt-in = true`.
ChatGPT Plus runs 1 worker at a time; Pro raises it to 3.

### Antigravity

```sh
agy plugin install <clone>/plugins/reprobit-antigravity
```

To load it for one project only, copy the folder to `.agents/plugins/reprobit-antigravity/`
in that project; Antigravity discovers plugins there, rules and hooks included.

| Agent | Tier | `/swarm` model | Job |
| --- | --- | --- | --- |
| lead | inherit | `gemini-4-hydrogen-high`; `gemini-4-neon-medium` for multi-module work | Queue, headers, verify, commits |
| `reprobit-scout` | `flash_lite` | `gemini-4-hydrogen-low` | Read-only triage |
| `reprobit-matcher` | `flash` | `gemini-4-hydrogen-high` | 1 to 4 functions in one file |
| `reprobit-writer` | `flash` | `gemini-4-hydrogen-high` | First source for unclaimed functions |
| `reprobit-heavy` | `pro` | `gemini-4-carbon-high` | Over 0x400 bytes, or stalled |

Concurrent authors use `workspace: "share"`. Google AI Pro runs 1 worker at a time and
keeps the lead on Hydrogen High; Ultra raises it to 3. Argon and Gemini 3.8 Flash are not
used.

### Pi

```sh
pi install <clone>/plugins/reprobit-pi
```

pi has no subagents. The package registers an `rbit` tool, which runs `rbit --json` and keeps
the last 50 KB or 2000 lines of output, writing the rest to a temporary file.

A scripted `pi -p` run needs `< /dev/null`: started from a background job with stdin left open,
it printed no events and ran no tool for 7 minutes, and with `/dev/null` the same run finished.

### Other Harnesses

The universal plugin's agents name no model, so they run on the lead's. For harnesses that
pick a model per spawn, such as ones serving Kimi, GLM, or DeepSeek, run the
`reprobit-setup` skill: it lists the models the harness reaches, trials a shortlist under the
price cap on the project's own functions, and writes the winners to `reprobit.agents.toml`
for one project or to the global `agents.toml`. To fill the map by
hand, copy [`agents.example.toml`](../plugins/reprobit/agents.example.toml) to
`reprobit.agents.toml` in the project, or to `agents.toml` in the directory `rbit tool home`
prints. The `reprobit-coordinate` skill reads it before each spawn. [Models](models.md) lists
each vendor's ids and prices as checked on 2026-12-01.

## MCP Server

The skills plugins register no MCP server. An agent with a shell runs `rbit --json`, which
costs no context until it runs, while every listed MCP tool's schema enters the context of
every turn. Install the server only for an agent that cannot run a shell, or that a harness
lets approve read-only tools alone.

| Harness | Install |
| --- | --- |
| Claude Code | `claude plugin install reprobit-mcp@reprobit` |
| Codex | `codex plugin add reprobit-mcp@reprobit` |
| Antigravity | `agy plugin install <clone>/plugins/mcp` |
| Any other | `{"command": "rbit", "args": ["mcp"]}` in its MCP settings |

The plugin starts `rbit mcp --tools status,setup,build,diff,verify,score,grind,locate,tool_list,triage,claim,submit`:
the project loop and the worker loop in 6,350 bytes of tool list, against 10,829 bytes for all 22 tools. `--tools`
names any subset; an unknown name stops the server with exit 2 and the list of tools.

`rbit mcp` serves the commands as MCP tools over stdio, one JSON-RPC message per line. It
answers the stateless `server/discover` of protocol 2026-07-28 and the `initialize`
handshake of 2025-03-26 through 2025-11-25. Each tool call is parsed as the matching command
line and returns that command's JSON once, as compact text.

| Tool | Command |
| --- | --- |
| `status`, `setup`, `build`, `verify`, `diff` | The project commands |
| `repair` | `rbit repair`: drop saved preludes the build no longer needs |
| `score`, `locate`, `behave`, `objdiff` | Per-function grades, library objects in a binary, behaviour checks, `objdiff.json` |
| `space`, `gc` | `rbit space` and `rbit gc` with `dir`, `keep_days`, and for `gc` `images` and `dry_run` |
| `grind` | `rbit grind` with `step`, `symbol`, `reference_object`, `family`, `limit`, `stall`, `timeout`, `accept` |
| `flags` | `rbit flags` with `step`, `symbol`, `reference_object`, `flag`, `limit`, `stall`, `timeout`, `accept`: one flag change per compile, saved only with `accept` and only when the unit keeps its matches |
| `triage`, `claim`, `submit` | The worker loop; `claim` takes `unit`, `name`, `timeout`, `attempts` and `stall`; `submit` takes `claim`, `source` and optional `as` |
| `tool_list`, `tool_info`, `tool_install`, `tool_remove` | The catalog commands |
| `schema` | `rbit schema project` or `catalog` |

Every reply holds its result once and stays under 22,000 characters (about 10,000 tokens). A
larger result becomes an error that names the tool's narrowing arguments and the
`rbit --json` command to run in a shell instead.

Each tool declares `readOnlyHint`, and `gc`, `tool_remove` and `repair` also declare
`destructiveHint`. Codex asks before each MCP call by default. Codex 0.172.0 rejects a
`[mcp_servers.reprobit]` table that only sets an approval mode, for a server a plugin
registers, with "invalid transport", so the Codex profiles leave it out. Headless `agy -p`
cannot ask before an MCP call; a scripted run allows the server in settings:
`--settings '{"permissions":{"allow":["mcp(reprobit-mcp_reprobit/*)"]}}'`. Antigravity starts
the server outside the project, so pass `dir` as an absolute path.

The server is optional at build time too: `cargo install --no-default-features` leaves it out.

## Writing Skills and Agent Briefs

Each vendor's own prompting guidance, read on 2026-12-01, and how the skills and agent
files keep to it. The prompts are shared across harnesses, so a rule one vendor gives holds
for all unless another vendor's guidance contradicts it.

Every row is a reading of the vendor's page; none is a live probe. Live runs on 2026-12-01
covered only Claude Code, Codex, Antigravity and Pi with Haiku 5.5 and Gemini 4 Hydrogen, each
running `rbit --json status`. The Kimi, MiniMax, DeepSeek, GLM, Qwen and Devstral rows are
unprobed, since Pi lists none of those models here; `reprobit-setup` trials them as served
before it gives one a role. Local runs on 2026-12-02 through Ollama, listed in
[Models](models.md#local-models), cover only those local builds; a 4-bit Qwen3-Coder 30B
never produced a tool call Pi could run.

| Rule | Vendor | Where ReproBit keeps it |
| --- | --- | --- |
| Plain instructions with a reason; replace emphatic "CRITICAL: You MUST" with a plain "Use this when"; say what to do over what to avoid | [Anthropic](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices) | Every skill and agent file; `rg -w 'MUST\|NEVER\|CRITICAL'` finds none |
| No blanket triggers such as "if in doubt, use X", which over-trigger | Anthropic | Skill descriptions name the job each skill does |
| Lower thinking through effort, not prompt text | Anthropic | Effort sits in each agent's `effort` or `model_reasoning_effort` field |
| A text-only end of turn is a report, not proof of done; end a prompt with a runnable check, since an agent can report done while broken | Anthropic, [Antigravity](https://antigravity.google/docs/learn/prompting) | Workers end with `MATCH` or `DRAFT N` and the `rbit --json verify` result; only `verify` certifies |
| For unsupervised work, name the outcome and which decisions need the user | [OpenAI](https://developers.openai.com/api/docs/guides/latest-model) | Worker briefs name the functions, the budget and the report line; headers, shared types and commits stay with the lead |
| Do not end a turn on a plan, a suggested next step or a handoff; stop only when blocked or before an irreversible step | [OpenAI](https://developers.openai.com/api/docs/guides/latest-model) (GPT-6.2, Task completion) | Worker briefs say to work until a match or a budget and report one line per function at the end |
| No flattery or pressure; exact limits over vague ones | [Google Cloud](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/prompts/prompt-design-strategies) | Budgets are counts: 25 builds, 3 attempts without progress, stop at 8 |
| Gate destructive actions in code, not prompt text | [Google Cloud](https://docs.cloud.google.com/gemini/docs/discover/engineer-agentic-prompts) | Antigravity's `pre-tool-command.mjs` hook and `rbit`'s exit codes |
| Keep skills small; run a script's `--help` before reading its source | [Antigravity](https://antigravity.google/docs/skills) | Skills give the command line to run; `rbit` and `fnscore.py` print usage on `--help` |
| No forced `tool_choice` on Fable 5.2, which returns a 400; no prefilled assistant turn, which the best-practices page says returns a 400 from Claude 4.6 on (the Fable 5.2 pages do not mention prefill) | Anthropic, [Fable 5.2](https://platform.claude.com/docs/en/models/fable-5-2/overview) | No plugin file prefills or forces a tool; `rg -i 'prefill\|tool_choice' plugins` finds none |
| Revisit "be concise" carried over from older prompts; put stable instructions in a developer message at the start of the input so they can cache | [OpenAI](https://developers.openai.com/api/docs/guides/latest-model) (the `prompt-guidance` URL serves this same page) | No plugin file says "be concise"; briefs ask for a reply under a word count instead |
| Send no `temperature`, `top_p` or `top_k` to Gemini 4; it ignores them with a deprecation header now and will reject them with a 400 later | [Google](https://ai.google.dev/gemini-api/docs/troubleshooting) | No plugin or config sets a sampling parameter |
| Run Gemini 3.5 Flash-Lite at `MEDIUM` or `HIGH` thinking as a subagent, since `MINIMAL` can end tool use early; it ignores custom `temperature`, `top_p` and `top_k`, errors on custom penalties, and rejects a request whose last turn is the model's | [Google](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/3-5-flash-lite) | No plugin agent runs on Flash-Lite and none sets a sampling parameter; [Models](models.md) names the thinking advice |
| Give concrete examples when a format or tone is specific; one prompt per job | Google | Each agent file holds one role; the report format appears once per brief |
| Retry a transient 429 with backoff; return any other error to the model so it corrects its arguments or plan | Google | The `reprobit` skill retries only when the error's `retryable` is true |
| Spawn subagents for parallel or isolated work; do a simple task directly | Anthropic | `reprobit-coordinate` has the lead run a one-job queue itself |
| Report a wrong test instead of working around it | Anthropic | `reprobit-match` reports a wrong reference, compile step or scorer instead of changing it |
| Never ask a model to write its reasoning in the reply; Claude 5.5 models might decline it as `reasoning_extraction` | [Anthropic](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/prompting-claude-opus-5-5#safeguard-refusals) | Briefs ask for a result line and what still differs; `rg -i 'reasoning\|step by step' plugins` finds only effort flags |
| Name the stops you want, since Sonnet 5.5 at low or medium effort may stop early to check in, and Opus 5.5 can end a turn on a status update | [Anthropic](https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/prompting-claude-sonnet-5-5#steer-initiative-and-scope) | Each worker brief says to work until a match or a budget, pausing only before an irreversible step |
| For third-party APIs, run Kimi K2.6 in Thinking mode at `temperature` 1.0 and `top_p` 0.95 (0.6 in Instant mode); turn on preserved thinking (`thinking.keep` `all`) only in Thinking mode | [Moonshot AI](https://huggingface.co/moonshotai/Kimi-K2.6) | No plugin or config sets a sampling parameter, so the harness or provider's values apply; `reprobit-setup` trials Kimi as served before giving it a role |
| Run Qwen3-Coder-Next at `temperature` 1.0, `top_p` 0.95, `top_k` 40, and Qwen3-Coder 480B at 0.7, 0.8, 20 with `repetition_penalty` 1.05; both have no thinking mode | [Qwen3-Coder-Next](https://huggingface.co/Qwen/Qwen3-Coder-Next), [Qwen3-Coder](https://huggingface.co/Qwen/Qwen3-Coder-480B-A35B-Instruct) | As for Kimi: the harness or provider sets sampling, and a role's `effort` has no thinking mode to set on these models |
| Run MiniMax M3 and its successor M3.1-Flash at `temperature` 1.0 and `top_p` 0.95; M3's `thinking` takes `enabled`, `adaptive` or `disabled`, and M3.1-Flash takes `reasoning_effort` `low` to `max` | [MiniMax M3](https://huggingface.co/MiniMaxAI/MiniMax-M3), [M3.1-Flash](https://huggingface.co/MiniMaxAI/MiniMax-M3.1-Flash) | As for Kimi |
| Run DeepSeek V4 self-hosted at `temperature` 1.0 and `top_p` 1.0; on the API, thinking is on by default at effort `high`, ignores `temperature`, and each later request that carries `tools` must carry back the full `reasoning_content` | [DeepSeek V4 card](https://huggingface.co/deepseek-ai/DeepSeek-V4-Pro), [DeepSeek API](https://api-docs.deepseek.com/guides/thinking_mode/) | As for Kimi; the harness owns the message history, so it carries `reasoning_content` back |
| Use GLM-5.3 at `reasoning_effort` `max` for coding (its default); reasoning is always on, and `clear_thinking` `false` keeps earlier reasoning in the context | [Z.AI GLM-5.3](https://docs.z.ai/guides/llm/glm-5.3), [Z.AI thinking](https://docs.z.ai/guides/capabilities/thinking-mode) | As for Kimi; Z.AI states no sampling values |

The Google prompting page covers Gemini 4 and 3.6+; Gemini 3.5 Flash-Lite's rules come from
its own model page, in the row above. Devstral 2's
[model card](https://huggingface.co/mistralai/Devstral-2-123B-Instruct-2512) states no
sampling values or prompting rules; its examples use `temperature` 0.15 and the Mistral Vibe
scaffold. Mistral [deprecated](https://docs.mistral.ai/models/devstral-2-25-12) Devstral 2 on
the API on 2026-05-22 and points new work to Mistral Medium 3.5.
