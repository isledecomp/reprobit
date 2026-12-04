#![cfg(test)]
//! House style for the prose a person or agent reads: Markdown headings use Title Case.

use std::fs;
use std::path::{Path, PathBuf};

/// Words a Title Case heading keeps lowercase unless they open it.
const SMALL: [&str; 17] = [
    "a", "an", "the", "and", "or", "nor", "but", "of", "in", "on", "to", "for", "with", "by", "at",
    "as", "from",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn markdown(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.map(|entry| entry.expect("readable entry").path()) {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        // `docs/external` holds saved third-party pages, not our prose.
        if path.is_dir() && !matches!(name, "external" | "target" | "node_modules" | ".git") {
            markdown(&path, found);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            found.push(path);
        }
    }
}

/// The words of a heading that break Title Case; code spans are exempt.
fn offenders(heading: &str) -> Vec<String> {
    let mut plain = String::new();
    for (index, part) in heading.split('`').enumerate() {
        if index % 2 == 0 {
            plain.push_str(part);
            plain.push(' ');
        }
    }
    plain
        .split_whitespace()
        .enumerate()
        .filter(|(index, word)| {
            word.chars().next().is_some_and(char::is_lowercase)
                && (*index == 0 || !SMALL.contains(word))
        })
        .map(|(_, word)| word.to_owned())
        .collect()
}

#[test]
fn headings_use_title_case() {
    let mut files = Vec::new();
    for dir in ["docs", "specs", "plugins", "examples"] {
        markdown(&repo().join(dir), &mut files);
    }
    for name in ["README.md", "CONTRIBUTING.md", "AGENTS.md", "GEMINI.md"] {
        files.push(repo().join(name));
    }
    let mut problems = Vec::new();
    for file in &files {
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        let mut fenced = false;
        for (number, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
            } else if !fenced && line.starts_with('#') {
                let heading = line.trim_start_matches('#');
                if heading.starts_with(' ') && !offenders(heading).is_empty() {
                    problems.push(format!("{}:{}: {}", file.display(), number + 1, line));
                }
            }
        }
    }
    assert!(files.len() >= 10, "found only {} files", files.len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
