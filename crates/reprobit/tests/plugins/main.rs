#![cfg(test)]
//! Packaging of the agent plugins under `plugins/`. Each harness installs a plugin as one
//! self-contained folder, so the universal skills are copied into every harness plugin; these
//! tests keep the copies identical, the descriptions within harness limits, and every path a
//! manifest or marketplace names present.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The longest skill or agent description any supported harness shows in full.
const DESCRIPTION_LIMIT: usize = 200;

const UNIVERSAL: &str = "reprobit";

/// The one plugin that registers `rbit mcp`; it carries no skills.
const MCP: &str = "mcp";

pub(crate) fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(crate) fn plugins() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(repo().join("plugins"))
        .expect("plugins/ exists")
        .map(|entry| entry.expect("readable entry").path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

pub(crate) fn children(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| entry.expect("readable entry").path())
        .collect();
    paths.sort();
    paths
}

/// Every file below `dir`, relative to it.
pub(crate) fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for path in children(&next) {
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path.strip_prefix(dir).expect("below dir").to_path_buf());
            }
        }
    }
    found.sort();
    found
}

/// The value of `key` in a Markdown file's YAML frontmatter, joining a folded (`>-`) value.
pub(crate) fn frontmatter(path: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(path).expect("readable Markdown");
    let body = text.strip_prefix("---\n")?;
    let head = &body[..body.find("\n---")?];
    let mut lines = head.lines();
    let prefix = format!("{key}:");
    let first = lines.by_ref().find(|line| line.starts_with(&prefix))?;
    let value = first[prefix.len()..].trim();
    if !value.starts_with('>') && !value.starts_with('|') {
        return Some(value.trim_matches('"').to_owned());
    }
    let folded: Vec<&str> = lines
        .take_while(|line| line.starts_with(' '))
        .map(str::trim)
        .collect();
    Some(folded.join(" "))
}

fn check_description(owner: &Path, description: Option<String>, problems: &mut Vec<String>) {
    match description {
        None => problems.push(format!("{}: no description", owner.display())),
        Some(text) if text.chars().count() > DESCRIPTION_LIMIT => problems.push(format!(
            "{}: description is {} chars, over {DESCRIPTION_LIMIT}",
            owner.display(),
            text.chars().count()
        )),
        Some(_) => {}
    }
}

fn assert_none(problems: &[String]) {
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn skills_are_named_for_their_directory_and_described_briefly() {
    let mut problems = Vec::new();
    let mut count = 0;
    for plugin in plugins() {
        for skill in children(&plugin.join("skills")) {
            let file = skill.join("SKILL.md");
            count += 1;
            let dir = skill
                .file_name()
                .expect("named")
                .to_string_lossy()
                .into_owned();
            if frontmatter(&file, "name").as_deref() != Some(dir.as_str()) {
                problems.push(format!("{}: name is not {dir}", file.display()));
            }
            check_description(&file, frontmatter(&file, "description"), &mut problems);
        }
    }
    assert!(count > 0, "no skills found");
    assert_none(&problems);
}

#[test]
fn agents_are_described_briefly() {
    let mut problems = Vec::new();
    let mut dirs: Vec<PathBuf> = plugins()
        .iter()
        .map(|plugin| plugin.join("agents"))
        .collect();
    dirs.push(repo().join(".codex/agents"));
    let mut count = 0;
    for agent in dirs.iter().flat_map(|dir| children(dir)) {
        count += 1;
        match agent.extension().and_then(|ext| ext.to_str()) {
            Some("md") => {
                if frontmatter(&agent, "name").is_none() {
                    problems.push(format!("{}: no name", agent.display()));
                }
                check_description(&agent, frontmatter(&agent, "description"), &mut problems);
            }
            Some("toml") => {
                let text = fs::read_to_string(&agent).expect("readable TOML");
                let table: toml::Table = toml::from_str(&text).expect("valid TOML");
                let description = table
                    .get("description")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                check_description(&agent, description, &mut problems);
            }
            _ => problems.push(format!("{}: not an agent file", agent.display())),
        }
    }
    assert!(count > 0, "no agents found");
    assert_none(&problems);
}

#[test]
fn harness_plugins_carry_identical_copies_of_the_universal_skills() {
    let universal = repo().join("plugins").join(UNIVERSAL).join("skills");
    let mut problems = Vec::new();
    let harnesses: Vec<PathBuf> = plugins()
        .into_iter()
        .filter(|plugin| !plugin.ends_with(UNIVERSAL) && !plugin.ends_with(MCP))
        .collect();
    assert!(!harnesses.is_empty(), "no harness plugins found");
    for plugin in harnesses {
        for skill in children(&universal) {
            let name = skill.file_name().expect("named");
            let copy = plugin.join("skills").join(name);
            let (want, got) = (files(&skill), files(&copy));
            if want != got {
                problems.push(format!(
                    "{}: files differ from {}",
                    copy.display(),
                    skill.display()
                ));
                continue;
            }
            for file in want {
                if fs::read(skill.join(&file)).ok() != fs::read(copy.join(&file)).ok() {
                    problems.push(format!(
                        "{}: differs; run `just plugins-sync`",
                        copy.join(&file).display()
                    ));
                }
            }
        }
    }
    assert_none(&problems);
}

#[test]
fn codex_agents_in_the_repo_match_the_plugin_copies() {
    let shipped = repo().join("plugins/reprobit-codex/agents");
    let local = repo().join(".codex/agents");
    assert_eq!(files(&shipped), files(&local));
    for file in files(&shipped) {
        assert_eq!(
            fs::read(shipped.join(&file)).ok(),
            fs::read(local.join(&file)).ok(),
            "{}",
            file.display()
        );
    }
}

/// Paths a manifest names: strings that start with `./`, and the `logo` and `icon` fields.
fn named_paths(value: &Value, key: Option<&str>, found: &mut Vec<String>) {
    match value {
        Value::String(text) if text.starts_with("./") || matches!(key, Some("logo" | "icon")) => {
            found.push(text.clone());
        }
        Value::Array(items) => items.iter().for_each(|item| named_paths(item, key, found)),
        Value::Object(map) => map.iter().for_each(|(k, v)| named_paths(v, Some(k), found)),
        _ => {}
    }
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("readable JSON")).expect("valid JSON")
}

#[test]
fn manifests_name_only_paths_that_exist() {
    const MANIFESTS: [&str; 4] = [
        ".claude-plugin/plugin.json",
        ".codex-plugin/plugin.json",
        "plugin.json",
        "package.json",
    ];
    let mut problems = Vec::new();
    let mut count = 0;
    for plugin in plugins() {
        for manifest in MANIFESTS
            .iter()
            .map(|name| plugin.join(name))
            .filter(|path| path.is_file())
        {
            count += 1;
            let mut paths = Vec::new();
            named_paths(&json(&manifest), None, &mut paths);
            for path in paths {
                let literal = path
                    .split('*')
                    .next()
                    .expect("one part")
                    .trim_end_matches('/');
                if !plugin.join(literal).exists() {
                    problems.push(format!("{}: {path} does not exist", manifest.display()));
                }
            }
        }
    }
    assert!(count >= 5, "found {count} manifests");
    assert_none(&problems);
}

#[test]
fn marketplaces_list_plugins_that_exist() {
    let claude = json(&repo().join(".claude-plugin/marketplace.json"));
    let codex = json(&repo().join(".agents/plugins/marketplace.json"));
    let mut problems = Vec::new();
    let entries = [
        (&claude, "/source", ".claude-plugin/plugin.json"),
        (&codex, "/source/path", ".codex-plugin/plugin.json"),
    ];
    for (market, pointer, manifest) in entries {
        let plugins = market["plugins"].as_array().expect("plugins array");
        assert!(!plugins.is_empty(), "empty marketplace");
        for plugin in plugins {
            let source = plugin
                .pointer(pointer)
                .and_then(Value::as_str)
                .expect("local source");
            let path = repo().join(source).join(manifest);
            if !path.is_file() {
                problems.push(format!("{source}: no {manifest}"));
                continue;
            }
            if json(&path)["name"] != plugin["name"] {
                problems.push(format!(
                    "{source}: manifest name differs from {}",
                    plugin["name"]
                ));
            }
        }
    }
    assert_none(&problems);
}

/// Every MCP server a plugin registers: its `mcp_config.json`, `.mcp.json`, and a manifest's
/// inline `mcpServers` object.
fn servers(plugin: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for name in ["mcp_config.json", ".mcp.json"] {
        if plugin.join(name).is_file() {
            found.push(name.to_owned());
        }
    }
    for manifest in [
        ".claude-plugin/plugin.json",
        ".codex-plugin/plugin.json",
        "plugin.json",
    ] {
        let path = plugin.join(manifest);
        if path.is_file() && json(&path).get("mcpServers").is_some() {
            found.push(format!("{manifest} mcpServers"));
        }
    }
    found
}

/// MCP-5: only the opt-in plugin starts the server.
#[test]
fn mcp_5_only_the_mcp_plugin_registers_a_server() {
    let mut problems = Vec::new();
    for plugin in plugins() {
        let found = servers(&plugin);
        if plugin.ends_with(MCP) {
            if !found.contains(&"mcp_config.json".to_owned()) {
                problems.push(format!("{}: registers no server", plugin.display()));
            }
        } else if !found.is_empty() {
            problems.push(format!("{}: registers {found:?}", plugin.display()));
        }
    }
    assert!(
        plugins().iter().any(|plugin| plugin.ends_with(MCP)),
        "no plugins/{MCP}"
    );
    assert_none(&problems);
}

/// A release moves every plugin manifest and the crate to one version together.
#[test]
fn every_plugin_manifest_carries_the_crate_version() {
    let expected = env!("CARGO_PKG_VERSION");
    let mut problems = Vec::new();
    let mut seen = 0;
    for plugin in plugins() {
        for path in files(&plugin) {
            let name = path.file_name().and_then(|name| name.to_str());
            if !matches!(name, Some("plugin.json" | "package.json")) {
                continue;
            }
            let full = plugin.join(&path);
            seen += 1;
            let found = json(&full)["version"].as_str().map(str::to_owned);
            if found.as_deref() != Some(expected) {
                problems.push(format!(
                    "{}: version {found:?}, want {expected}",
                    full.display()
                ));
            }
        }
    }
    assert!(seen >= 10, "found only {seen} manifests");
    assert_none(&problems);
}

/// Runs the universal `fnscore.py` in a scratch directory whose log for `_f` holds `log`,
/// scoring objects that do not exist; returns the exit code and stdout.
fn fnscore(log: &[&str], extra: &[&str]) -> (i32, String) {
    let dir = tempfile::tempdir().expect("scratch dir");
    let logs = dir.path().join(".reprobit/logs/fnscore");
    fs::create_dir_all(&logs).expect("log dir");
    let mut rows = String::new();
    for (at, score) in log.iter().enumerate() {
        writeln!(rows, "{at:016x}\t{score}").expect("row");
    }
    fs::write(logs.join("_f.tsv"), rows).expect("log");
    fs::write(dir.path().join("f.c"), "int f(void) { return 1; }\n").expect("source");
    let script = repo().join("plugins/reprobit/skills/reprobit-match/scripts/fnscore.py");
    let python = if cfg!(windows) { "python" } else { "python3" };
    let done = std::process::Command::new(python)
        .arg(script)
        .args(["missing-ref.o", "missing-built.o", "_f", "--source", "f.c"])
        .args(extra)
        .current_dir(dir.path())
        .output()
        .expect("python runs");
    (
        done.status.code().expect("exit code"),
        String::from_utf8_lossy(&done.stdout).into_owned(),
    )
}

/// MATCH-1: the scorer refuses an attempt past the function's budget.
#[test]
fn match_1_the_scorer_stops_a_function_at_its_budget() {
    let log: Vec<String> = (0..25).map(|at| format!("DIFF {}", 30 - at)).collect();
    let log: Vec<&str> = log.iter().map(String::as_str).collect();

    let (code, out) = fnscore(&log, &[]);
    assert_eq!(code, 4, "{out}");
    assert!(out.starts_with("STOP"), "{out}");

    let (code, out) = fnscore(&log, &["--budget", "30"]);
    assert_eq!(code, 2, "{out}");
}

/// MATCH-2: the scorer refuses an attempt after 8 that did not improve.
#[test]
fn match_2_the_scorer_stops_a_stalled_function() {
    let stalled = [
        "DIFF 5", "DIFF 5", "DIFF 6", "DIFF 7", "DIFF 5", "DIFF 9", "DIFF 6", "DIFF 5", "DIFF 8",
    ];
    let (code, out) = fnscore(&stalled, &[]);
    assert_eq!(code, 4, "{out}");
    assert!(out.starts_with("STOP"), "{out}");

    let (code, out) = fnscore(
        &[
            "DIFF 5", "DIFF 6", "DIFF 6", "DIFF 6", "DIFF 6", "DIFF 6", "DIFF 6", "DIFF 6",
        ],
        &[],
    );
    assert_eq!(code, 2, "{out}");
}

/// MATCH-3: the scorer refuses an attempt once its timeout passed since the first timed one.
#[test]
fn match_3_the_scorer_stops_at_its_timeout() {
    let log = ["DIFF 5\t1000"];

    let (code, out) = fnscore(&log, &[]);
    assert_eq!(code, 4, "{out}");
    assert!(out.starts_with("STOP timeout"), "{out}");

    let (code, out) = fnscore(&log, &["--timeout", "100000000000"]);
    assert_eq!(code, 2, "{out}");
}

/// MATCH-4: each `STOP` names its reason, and `--stall` raises the stall limit.
#[test]
fn match_4_each_stop_names_its_reason() {
    let budget: Vec<String> = (0..25).map(|at| format!("DIFF {}", 30 - at)).collect();
    let budget: Vec<&str> = budget.iter().map(String::as_str).collect();
    let (_, out) = fnscore(&budget, &[]);
    assert!(out.starts_with("STOP budget _f"), "{out}");

    let stalled = [
        "DIFF 5", "DIFF 5", "DIFF 6", "DIFF 7", "DIFF 5", "DIFF 9", "DIFF 6", "DIFF 5", "DIFF 8",
    ];
    let (_, out) = fnscore(&stalled, &[]);
    assert!(out.starts_with("STOP stall _f"), "{out}");

    let (code, out) = fnscore(&stalled, &["--stall", "9"]);
    assert_eq!(code, 2, "{out}");
}
