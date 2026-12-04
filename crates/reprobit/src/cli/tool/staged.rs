//! `rbit tool run` for a tool that needs a runner. The run is staged the way
//! a project step is, so it sees the same paths and, like a step, only the
//! files it was given.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::json;

use crate::cli::Outcome;
use crate::project::{Loaded, Paths, Step};
use crate::runner::{Mode, Stage};
use crate::tools::{Installed, copy};
use crate::{build, digest, home, ui};

/// Names a staged directory argument never brings along.
const NEVER: [&str; 3] = [".git", "target", "node_modules"];

/// Runs `program` of `tool` under `mode` with `args`, staged from the current
/// directory `cwd` (canonical), and writes what the run changed or created in
/// its working directory back to `cwd`.
///
/// # Errors
///
/// Fails, before anything starts, on an argument that names a path outside
/// `cwd` or a reference binary; also when the runner cannot start.
pub(super) fn run(
    tool: &Installed,
    program: &Path,
    mode: Mode,
    project: Option<&Loaded>,
    cwd: &Path,
    args: &[String],
) -> Result<Outcome> {
    mode.ready()?;
    let given = given(cwd, project, args)?;
    let state = project.map_or_else(|| home::root().join("run"), Loaded::state);
    let _lock = build::lock_state(&state)?;
    let paths = project.map_or_else(
        || Paths::standard(mode.dos()),
        |loaded| loaded.project.paths(mode.dos()),
    );
    let headers = match project {
        Some(loaded) => build::sources(loaded)?.1,
        None => Vec::new(),
    };
    // The lock makes this directory ours alone; start it empty and leave nothing behind.
    let root = state.join("tool-stage");
    remove(&root)?;
    let result = staged(
        tool, program, mode, &root, &paths, &headers, cwd, args, &given, &state,
    );
    if let Err(error) = remove(&root) {
        ui::note(&format!("{error:#}"));
    }
    result
}

fn remove(root: &Path) -> Result<()> {
    match fs::remove_dir_all(root) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("cannot remove {}", root.display()))
        }
        _ => Ok(()),
    }
}

/// Everything `run` does once the stage directory `root` is ours.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site, each value is a distinct input"
)]
fn staged(
    tool: &Installed,
    program: &Path,
    mode: Mode,
    root: &Path,
    paths: &Paths,
    headers: &[String],
    cwd: &Path,
    args: &[String],
    given: &[String],
    state: &Path,
) -> Result<Outcome> {
    let stage = Stage::create(root, cwd, headers, &tool.root, paths, mode, state)?;
    let build = stage.build();
    let mut before = BTreeMap::new();
    for relative in given {
        let to = build.join(relative);
        copy(&cwd.join(relative), &to)?;
        before.insert(relative.clone(), digest::file(&to)?);
    }
    let step: Step = serde_json::from_value(json!({ "id": "tool-run", "program": program }))?;
    let finished = stage.launch(&step, program, true, args, &tool.tool.env);
    stage.finish();
    let output = finished?;
    let mut written = Vec::new();
    for relative in digest::files(&build, &[])? {
        let from = build.join(&relative);
        if before.get(&relative) != Some(&digest::file(&from)?) {
            copy(&from, &cwd.join(&relative))?;
            written.push(relative);
        }
    }
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(Outcome {
        ok: output.status.success(),
        json: json!({
            "status": output.status.code(),
            "runner": stage.mode().name(),
            "written": written,
            "log": log,
        }),
        text: log,
    })
}

/// The files, as `/`-separated paths below `cwd`, that `args` give the run: each
/// argument naming an existing file, or the files below one naming a directory.
fn given(cwd: &Path, project: Option<&Loaded>, args: &[String]) -> Result<Vec<String>> {
    let references: Vec<PathBuf> = project.map_or_else(Vec::new, |loaded| {
        loaded
            .project
            .targets
            .iter()
            .filter_map(|target| fs::canonicalize(cwd.join(&target.reference)).ok())
            .collect()
    });
    let mut skip = NEVER.to_vec();
    if let Some(loaded) = project {
        skip.push(loaded.project.state.as_str());
    }
    let mut given = Vec::new();
    for whole in args.iter().filter(|arg| !arg.is_empty()) {
        let arg = path_of(cwd, whole);
        let wanted = normalized(&cwd.join(arg));
        let outside = || {
            format!(
                "argument `{arg}` names a path outside the current directory; a staged run sees only files below it"
            )
        };
        let real = match fs::canonicalize(cwd.join(arg)) {
            Ok(real) => real,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // An output name, or a switch such as `/Fo`: passed on as is,
                // unless it climbs out of the directory.
                ensure!(wanted.starts_with(cwd), "{}", outside());
                continue;
            }
            Err(error) => return Err(error).with_context(|| format!("cannot read `{arg}`")),
        };
        ensure!(
            real.starts_with(cwd) && wanted.starts_with(cwd),
            "{}",
            outside()
        );
        ensure!(
            !references.contains(&real),
            "argument `{arg}` is a reference binary; a run may never see one"
        );
        let relative = wanted.strip_prefix(cwd)?;
        if !real.is_dir() {
            given.push(slashed(relative));
            continue;
        }
        for file in digest::files(&real, &skip)? {
            let inside = fs::canonicalize(real.join(&file))
                .is_ok_and(|real| real.starts_with(cwd) && !references.contains(&real));
            if inside {
                given.push(slashed(&relative.join(&file)));
            } else {
                ui::note(&format!(
                    "not staging {file}: it links outside the directory or is a reference"
                ));
            }
        }
    }
    given.sort();
    given.dedup();
    Ok(given)
}

/// The path `arg` stands for: `arg` itself when it names something, else the
/// part after a glued flag (`-Iinclude`, `--out=x`) when that part is absolute
/// or climbs out of `cwd`, or names something below it, else `arg` (a switch such as `-O4,p`).
fn path_of<'a>(cwd: &Path, arg: &'a str) -> &'a str {
    if cwd.join(arg).exists() {
        return arg;
    }
    let rest = match arg.strip_prefix("--") {
        Some(long) => long.split_once('=').map(|(_, value)| value),
        None => arg
            .strip_prefix('-')
            .filter(|short| !short.starts_with('-'))
            .and_then(|short| short.char_indices().nth(1).map(|(at, _)| &short[at..])),
    };
    match rest {
        Some(rest)
            if !rest.is_empty()
                && (Path::new(rest).is_absolute()
                    || Path::new(rest).starts_with("..")
                    || cwd.join(rest).exists()) =>
        {
            rest
        }
        _ => arg,
    }
}

/// `path` with `.` and `..` resolved by name alone.
fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
