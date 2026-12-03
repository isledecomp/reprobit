//! `rbit mcp`: the CLI's commands as MCP tools over stdio. Each tool call is
//! parsed as the equivalent command line and returns that command's `--json`
//! value, so agents and people see one behaviour. Answers both the stateless
//! 2026-07-28 protocol (`server/discover`) and the older `initialize` handshake.

use std::io::{self, BufRead, Write};

use anyhow::{Result, bail};
use clap::Parser;
use serde_json::{Map, Value, json};

use crate::cli::{self, Cli};
use crate::{failure, ui};

mod tools;

use tools::{Arg, Spec, TOOLS};

const VERSIONS: &[&str] = &["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"];
const INSTRUCTIONS: &str = "ReproBit rebuilds binaries byte for byte with their original compilers. \
Call status first; it names the next step. verify is the only call that certifies a match.";

/// The tools a session serves: every one, or those `--tools` named, in [`TOOLS`] order.
fn served(names: &[String]) -> Result<Vec<&'static Spec>> {
    let unknown: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| !TOOLS.iter().any(|tool| tool.0 == *name))
        .collect();
    if !unknown.is_empty() {
        let known: Vec<&str> = TOOLS.iter().map(|tool| tool.0).collect();
        bail!(
            "no MCP tool {}; the tools are {}",
            unknown.join(", "),
            known.join(", ")
        );
    }
    Ok(TOOLS
        .iter()
        .filter(|tool| names.is_empty() || names.iter().any(|name| name == tool.0))
        .collect())
}

fn tool_list(tools: &[&Spec]) -> Value {
    let tools: Vec<Value> = tools
        .iter()
        .map(|(name, _, description, args)| {
            let mut properties = Map::new();
            for (arg, _, kind, _, about) in *args {
                let mut schema = json!({ "type": kind, "description": about });
                if *kind == "array" {
                    schema["items"] = json!({ "type": "string" });
                }
                properties.insert((*arg).into(), schema);
            }
            let required: Vec<&str> = args.iter().filter(|item| item.3).map(|item| item.0).collect();
            let mut schema = json!({ "type": "object", "properties": properties, "additionalProperties": false });
            // Every tool's schema is in each agent's context, so an empty list is left out.
            if !required.is_empty() {
                schema["required"] = json!(required);
            }
            let mut annotations = json!({ "readOnlyHint": READ_ONLY.contains(name) });
            if DESTRUCTIVE.contains(name) {
                annotations["destructiveHint"] = json!(true);
            }
            json!({ "name": name, "description": description, "inputSchema": schema, "annotations": annotations })
        })
        .collect();
    json!({ "resultType": "complete", "tools": tools })
}

/// Tools that change nothing on disk. Codex's `writes` approval mode runs these without
/// asking and asks before every other tool.
const READ_ONLY: &[&str] = &[
    "status",
    "progress",
    "triage",
    "diff",
    "locate",
    "space",
    "schema",
    "tool_list",
    "tool_info",
];

/// Tools that delete what the project cannot rebuild from its sources and the catalog alone:
/// installed tools, cached steps, scratch, and preludes grind found.
const DESTRUCTIVE: &[&str] = &["gc", "tool_remove", "repair"];

/// The largest result text a reply carries. Dense JSON measured about 2.2 characters per
/// token in Claude Code, so 22,000 characters stays inside a 10,000-token budget.
const BUDGET: usize = 22_000;

/// The error that replaces a result over [`BUDGET`].
fn over_budget(length: usize, words: &[&str], args: &[(&str, Arg, &str, bool, &str)]) -> String {
    let optional: Vec<String> = args
        .iter()
        .filter(|arg| !arg.3 && arg.0 != "dir")
        .map(|arg| format!("`{}`", arg.0))
        .collect();
    let narrow = if optional.is_empty() {
        String::new()
    } else {
        format!("Narrow it with {}, or run", optional.join(", "))
    };
    let run = if narrow.is_empty() { "Run" } else { &narrow };
    format!(
        "The result is {length} characters, over this server's {BUDGET}-character reply budget \
         (about 10,000 tokens). {run} `rbit --json {}` in a shell and read its output from a file.",
        words.join(" ")
    )
}

fn argv(
    words: &[&str],
    args: &[(&str, Arg, &str, bool, &str)],
    given: &Map<String, Value>,
) -> Vec<String> {
    let mut argv = vec!["rbit".to_owned(), "--quiet".to_owned()];
    argv.extend(words.iter().map(|word| (*word).to_owned()));
    let text = |value: &Value| {
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned)
    };
    for (name, kind, ..) in args {
        let Some(value) = given.get(*name) else {
            continue;
        };
        let values: Vec<String> = value.as_array().map_or_else(
            || vec![text(value)],
            |items| items.iter().map(text).collect(),
        );
        let flag = format!("--{}", name.replace('_', "-"));
        match kind {
            Arg::Dir | Arg::Positional => argv.extend(values),
            Arg::Flag => values
                .into_iter()
                .for_each(|value| argv.extend([flag.clone(), value])),
            Arg::Switch if value.as_bool() == Some(true) => argv.push(flag),
            Arg::Switch => {}
        }
    }
    argv
}

fn call(tools: &[&Spec], params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    let given = params["arguments"].as_object().cloned().unwrap_or_default();
    let Some((_, words, _, args)) = tools.iter().find(|tool| tool.0 == name) else {
        let names: Vec<&str> = tools.iter().map(|tool| tool.0).collect();
        let text = format!("no tool {name}; this server serves {}", names.join(", "));
        return json!({ "resultType": "complete", "isError": true, "content": [{ "type": "text", "text": text }] });
    };
    let outcome = Cli::try_parse_from(argv(words, args, &given))
        .map_err(|error| anyhow::Error::new(failure::Usage(error.to_string())))
        .and_then(|parsed| cli::run(parsed.command));
    let (ok, value) = match outcome {
        Ok(outcome) => (outcome.ok, outcome.json),
        Err(error) => (false, failure::json(&error)),
    };
    // One copy: a `structuredContent` beside the text doubled every reply an agent reads.
    let text = value.to_string();
    if text.len() > BUDGET {
        return json!({
            "resultType": "complete",
            "isError": true,
            "content": [{ "type": "text", "text": over_budget(text.len(), words, args) }],
        });
    }
    json!({
        "resultType": "complete",
        "isError": !ok,
        "content": [{ "type": "text", "text": text }],
    })
}

fn server_info() -> Value {
    json!({ "name": "reprobit", "version": env!("CARGO_PKG_VERSION") })
}

fn respond(tools: &[&Spec], request: &Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let params = &request["params"];
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = if VERSIONS.contains(&asked) {
                asked
            } else {
                VERSIONS[1]
            };
            json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": server_info(), "instructions": INSTRUCTIONS })
        }
        "server/discover" => json!({
            "resultType": "complete",
            "supportedVersions": VERSIONS,
            "capabilities": { "tools": {} },
            "instructions": INSTRUCTIONS,
            "_meta": { "io.modelcontextprotocol/serverInfo": server_info() },
        }),
        "tools/list" => tool_list(tools),
        "tools/call" => call(tools, params),
        "ping" => json!({}),
        method => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("unknown method {method}") } }),
            );
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Serves `names` (every tool when empty) until stdin closes. Progress goes to stderr,
/// never stdout.
pub(crate) fn serve(names: &[String]) -> Result<()> {
    let tools = served(names)?;
    ui::set_quiet(true);
    let stdout = io::stdout();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => respond(&tools, &request),
            Err(error) => Some(
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": error.to_string() } }),
            ),
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}
