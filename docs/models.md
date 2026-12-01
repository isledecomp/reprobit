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
| `claude-haiku-5-5` | 1M / 128K | 0.10 / 0.50 up to a 100K prompt | [Anthropic](https://platform.claude.com/docs/en/models/claude-haiku-5-5/overview) |
| `claude-sonnet-5-5` | 1M / 128K | 2 / 10 | [Anthropic](https://platform.claude.com/docs/en/models/claude-sonnet-5-5/overview) |
| `claude-opus-5-5` | 1M / 128K | 4 / 20 | [Anthropic](https://platform.claude.com/docs/en/models/claude-opus-5-5/overview) |
| `claude-fable-5-2` | 1M / 128K | 8 / 40 | [Anthropic](https://platform.claude.com/docs/en/models/claude-fable-5-2/overview) |
| `claude-mythos-5-2` | 1M / 128K | 8 / 40 | [Anthropic](https://platform.claude.com/docs/en/models/claude-mythos-5-2/overview); verified organizations only |
| `gemini-3.5-flash-lite` | 1M / 64K | not found | [Google Cloud](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/gemini/3-5-flash-lite) |

Gemini 4 Hydrogen, Neon, Carbon and Argon are Antigravity model names with an effort suffix,
such as `gemini-4-neon-xhigh`, not API ids. Neon holds up to 512K tokens; Hydrogen is the
default on free and Plus plans, Carbon needs a paid plan, and Argon is Enterprise only
([Antigravity](https://antigravity.google/docs/models)). Google's page on Gemini 3.5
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

DeepSeek's peak hours are 01:00 to 04:00 and 06:00 to 10:00 UTC on weekdays. The API name
`deepseek-v4-pro` was not confirmed on the pricing page; take the name the harness lists.

## Open-Weight Coding Models

Prices here come from aggregators, not vendors, and were not confirmed on 2026-12-01: Kimi
K2.6 (`moonshotai/kimi-k2.6`), Qwen3-Coder-Next (`qwen/qwen3-coder-next`), Qwen3-Coder 480B
(`qwen/qwen3-coder`), MiniMax M3 (`minimax/minimax-m3`) and Devstral 2
(`mistralai/devstral-2512`). Each reaches a harness through its own provider or OpenRouter, so
trial it with `reprobit-setup` before giving it a role.
