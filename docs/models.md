# Models

Checked on 2026-12-01 against each vendor's docs. Prices are US dollars per million input and
output tokens through the API; a subscription harness spends plan quota instead. A harness
can reach a model only when its own list shows it, so the `reprobit-setup` skill starts from
that list and trials the shortlist on the user's functions. This page is the shortlist's
background, not a role map.

## Where Models Are Fixed

| Harness | Models | Why |
| --- | --- | --- |
| Claude Code | Pinned per agent: Haiku, Sonnet and Opus 5.5; Fable 5.2 only with `opt-in = true` | Its agents serve only Claude models |
| Codex | Pinned roles and lead profiles on GPT-6 | Its roles run on the account's GPT models; `codex debug models` lists them |
| Antigravity | Tiers `flash` and `pro` in agent files; the lead picks any model `agy models` lists | `agy models` lists Claude Opus and Sonnet 5.5 beside Gemini 4 |
| pi, OpenCode and others | Chosen by `reprobit-setup` | They reach many vendors' models |

## Frontier

| Model id | Context / output | Price in / out | Source |
| --- | --- | --- | --- |
| `gpt-6-luna` | 1.05M / 128K | 0.10 / 0.50 | [OpenAI](https://developers.openai.com/api/docs/models/gpt-6-luna) |
| `gpt-6.1-terra` | 1.05M / 128K | 1.00 / 5.00 | [OpenAI](https://developers.openai.com/api/docs/models/gpt-6.1-terra) |
| `gpt-6.2-sol` | 1.05M / 128K | 2.00 / 10.00 | [OpenAI](https://developers.openai.com/api/docs/models/gpt-6.2-sol) |
| `gpt-6.2-astra` | 1.05M / 128K | 8.00 / 40.00 | [OpenAI](https://developers.openai.com/api/docs/models/gpt-6.2-astra) |
| `claude-haiku-5-5` | 1M / 128K | 0.10 / 0.50 up to a 100K prompt | [Anthropic](https://platform.claude.com/docs/en/models/haiku-5-5/overview) |
| `claude-sonnet-5-5` | 1M / 128K | 2 / 10 | [Anthropic](https://platform.claude.com/docs/en/models/sonnet-5-5/overview) |
| `claude-opus-5-5` | 1M / 128K | 4 / 20 | [Anthropic](https://platform.claude.com/docs/en/models/opus-5-5/overview) |
| `claude-fable-5-2` | 1M / 128K | 8 / 40 | [Anthropic](https://platform.claude.com/docs/en/models/fable-5-2/overview) |
| `claude-mythos-5-2` | 1M / 128K | 8 / 40 | [Anthropic](https://platform.claude.com/docs/en/models/mythos-5-2/overview); verified organizations only |
| `gemini-3.5-flash-lite` | 1M / 64K | 0.30 / 2.50 | [Gemini API](https://ai.google.dev/gemini-api/docs/models/gemini-3.5-flash-lite), [AI Studio](https://aistudio.google.com/docs/latest-model) |
| `gemini-4-hydrogen` | 1M | 1.50 / 7.50 | [AI Studio](https://aistudio.google.com/docs/models/gemini-4-hydrogen) |
| `gemini-4-neon` | 1M | 3.00 / 15.00 | [AI Studio](https://aistudio.google.com/docs/models/gemini-4-neon) |
| `gemini-4-carbon` | 1M | 4.00 / 20.00 from 2026-12-01 (2 / 10 before) | [AI Studio](https://aistudio.google.com/docs/models/gemini-4-carbon) |
| `gemini-4-argon` | 1M | as Carbon | [AI Studio](https://aistudio.google.com/docs/models/gemini-4-argon) |

GPT-6 Luna and 6.1 Terra take `none`, `low`, `medium` (the default), `high`, `xhigh` and
`max`. GPT-6.2 Sol and Astra take `low` to `max` and reject `none`
([OpenAI](https://developers.openai.com/api/docs/models)). Claude Haiku, Sonnet and Opus 5.5 and
Fable 5.2 take `low` to `max`; the defaults are `medium` for Haiku and Opus and `high` for
Sonnet and Fable ([Anthropic](https://platform.claude.com/docs/en/build-with-claude/effort)).
Gemini 4 Carbon's price doubled on 2026-12-01 to $20 output, at the user's cap and not past
it, so it keeps the one role it had: `reprobit-heavy`, for functions over 0x400 bytes and
drafts stuck after a matcher job.

The Gemini API serves Gemini 4 under the plain ids above. Antigravity adds an effort suffix,
such as `gemini-4-neon-xhigh`. Neon holds up to 512K tokens there; Hydrogen is the
default on free and Plus plans, Carbon needs a paid plan, and Argon is Enterprise only
([Antigravity](https://antigravity.google/docs/models)). Hydrogen and Neon take `low` to
`xhigh`; Carbon and Argon take `low` to `high`. Hydrogen and Neon default to `medium` in
Antigravity (its Neon section and the
[Hydrogen post](https://antigravity.google/blog/gemini-4-hydrogen-in-google-antigravity)) but
to `high` in the Gemini API ([thinking levels](https://ai.google.dev/gemini-api/docs/thinking)).
Carbon and Argon default to `medium` in the Gemini API. In Antigravity their `medium` default
is inferred: neither model's post names one, and the models page only says "most" adjustable
Gemini models default to `Medium`. A brief that needs a level names it.
One test of 56 requests found Hydrogen at `xhigh` spent about 3 times the thinking tokens of
`high` with no better answers ([Ofox](https://ofox.ai/blog/gemini-4-thinking-levels/)), so
roles stay at `high` or below.

Antigravity does not serve Gemini 3.5 Flash-Lite: no plan in its model table lists it, and
`agy models` (agy 1.5.21, an account with Neon and Carbon) listed none on 2026-12-01. An agent file's `flash_lite`
or `pro` tier maps to a model on Google's side, with no setting to change it
([antigravity-cli#1846](https://github.com/google-antigravity/antigravity-cli/issues/1846)),
so `/swarm` briefs name a literal id such as `gemini-4-hydrogen-low`. Flash-Lite is reachable
through the Gemini API as `gemini-3.5-flash-lite`, in pi, OpenCode and other harnesses that
take a Google API key, where `reprobit-setup` can trial it. Google's page on Gemini 3.5
Flash-Lite advises medium or high thinking for subagents, as minimal thinking can end tool
use early.

## Chinese Vendors

| Model id | Context / output | Price in / out | Source |
| --- | --- | --- | --- |
| `glm-5.4` | 1M / 128K | API not yet open | [Z.AI](https://docs.z.ai/guides/llm/glm-5.4) |
| `glm-5.3-flash` | 1M / 128K | 0.15 / 0.50 | [Z.AI pricing](https://docs.z.ai/guides/overview/pricing) |
| `glm-5.3-flashx` | 1M / 128K | 0.37 / 1.25 | [Z.AI pricing](https://docs.z.ai/guides/overview/pricing) |
| `deepseek-flash` (DeepSeek-V4.1-Flash-1017) | 1M / 384K | 0.15 / 0.60 off-peak, double at peak | [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/) |
| DeepSeek-V4-Pro-0813 | not found | 0.66 / 1.98 off-peak, double at peak | [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/) |
| `GLM-5.3` | not found | 1.40 / 4.40 | [Z.AI pricing](https://docs.z.ai/guides/overview/pricing) |
| `mimo-v2.6-flash` | 1M / 128K | 0.14 / 0.28 | [Xiaomi MiMo](https://mimo.mi.com/docs/price/pay-as-you-go) |
| `mimo-v2.6-pro` | not found | 0.435 / 0.87 | [Xiaomi MiMo](https://mimo.mi.com/docs/price/pay-as-you-go) |
| `MiniMax-M3.1-Flash` | not found | 0.15 / 0.60 | [MiniMax](https://platform.minimax.io/docs/pricing/overview) |

DeepSeek's peak hours are 01:00 to 04:00 and 06:00 to 10:00 UTC on weekdays. The API name
`deepseek-v4-pro` was not confirmed on the pricing page; take the name the harness lists.

## Open-Weight Coding Models

Prices here come from aggregators, not vendors, and were not confirmed on 2026-12-01: Kimi
K2.6 (`moonshotai/kimi-k2.6`), Qwen3-Coder-Next (`qwen/qwen3-coder-next`), Qwen3-Coder 480B
(`qwen/qwen3-coder`), MiniMax M3 (`minimax/minimax-m3`) and Devstral 2
(`mistralai/devstral-2512`). Each reaches a harness through its own provider or OpenRouter, so
trial it with `reprobit-setup` before giving it a role.
