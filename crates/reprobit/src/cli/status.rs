//! `rbit status`: whether the project is ready to build, the last verification, and the next step.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use super::Outcome;
use crate::catalog::Catalog;
use crate::project::Loaded;
use crate::runner::Mode;
use crate::{binary, build, tools, verify as check};

pub(super) fn status(dir: &Path) -> Result<Outcome> {
    let loaded = Loaded::open(dir)?;
    let catalog = Catalog::load()?;
    let mut checks: Vec<(String, bool, String)> = Vec::new();
    let compiler = build::compiler(&loaded, &catalog);
    checks.push(match &compiler {
        Ok(found) => (
            format!("compiler {}", loaded.project.toolchain.compiler),
            true,
            found.root.display().to_string(),
        ),
        Err(error) => (
            format!("compiler {}", loaded.project.toolchain.compiler),
            false,
            format!("{error:#}"),
        ),
    });
    if let Ok(found) = &compiler {
        checks.push(
            match Mode::pick(
                loaded
                    .project
                    .toolchain
                    .runs
                    .as_ref()
                    .unwrap_or(&found.tool.runs),
                &loaded.project.toolchain.runner,
            ) {
                Ok(mode) => match mode.ready() {
                    Ok(()) => ("runner".into(), true, mode.name().into()),
                    Err(error) => ("runner".into(), false, format!("{error:#}")),
                },
                Err(error) => ("runner".into(), false, format!("{error:#}")),
            },
        );
    }
    for id in &loaded.project.toolchain.tools {
        let found = tools::find(&catalog, id)?;
        checks.push((
            format!("tool {id}"),
            found.is_some(),
            if found.is_some() {
                "installed".into()
            } else {
                "run `rbit setup`".into()
            },
        ));
    }
    checks.push((
        "steps".into(),
        !loaded.project.steps.is_empty(),
        format!("{} declared", loaded.project.steps.len()),
    ));
    checks.extend(reference_checks(&loaded));
    let last = check::report_dir(&loaded).join("report.json");
    let last = fs::read_to_string(&last)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let verified = last
        .as_ref()
        .and_then(|report| report["identical"].as_bool());
    let progress = last.map_or(Value::Null, |report| report["progress"].clone());
    let ready = checks.iter().all(|(_, ok, _)| *ok);
    let next = checks.iter().find(|(_, ok, _)| !ok).map_or_else(
        // A project with no target is not unready, since `setup` and `score` need none,
        // but `verify` refuses it, so the next step is to declare one.
        || match verified {
            _ if loaded.project.targets.is_empty() => {
                "add a [[target]] with an artifact and a reference to reprobit.toml, for `verify` to compare"
                    .to_owned()
            }
            Some(true) => "nothing; the last verification passed".to_owned(),
            Some(false) => {
                "`rbit diff` to see what differs, or `rbit grind` on a mismatched function"
                    .to_owned()
            }
            None => "`rbit verify`".to_owned(),
        },
        |(name, _, detail)| format!("fix {name}: {detail}"),
    );
    let mut text = String::new();
    for (name, ok, detail) in &checks {
        writeln!(
            text,
            "{} {name}: {detail}",
            if *ok { "ok  " } else { "todo" }
        )?;
    }
    write!(text, "Next: {next}")?;
    let json = json!({
        "ready": ready,
        "verified": verified,
        "progress": progress,
        "next": next,
        "checks": checks.iter().map(|(name, ok, detail)| json!({ "name": name, "ok": ok, "detail": detail })).collect::<Vec<_>>(),
    });
    Ok(Outcome {
        ok: ready,
        json,
        text,
    })
}

/// One status line per target: whether its original is present and pinned.
fn reference_checks(loaded: &Loaded) -> Vec<(String, bool, String)> {
    let mut checks = Vec::new();
    for target in &loaded.project.targets {
        let path = loaded.root.join(&target.reference);
        let detail = match fs::read(&path) {
            Err(_) => Err(format!("place the original at {}", target.reference)),
            Ok(mut bytes) => binary::normalize(&mut bytes, &target.normalize)
                .and_then(|_| check::check_reference(target, &bytes))
                .map(|()| target.reference.clone())
                .map_err(|error| format!("{error:#}")),
        };
        checks.push((
            format!("reference {}", target.id),
            detail.is_ok(),
            detail.unwrap_or_else(|error| error),
        ));
    }
    checks
}
