//! `rbit permute`: decomp-permuter on one function, behind a near-miss gate.
//! The permuter compiles each candidate through a `compile.sh` that calls back
//! into `rbit`, so the step's own compiler, flags and runner build it and each
//! compile counts against the loop's limits. Its scores are hints: an output is
//! found only when `rbit` rebuilds it and the function's bytes equal the reference.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::addon::Judge;
use crate::catalog::Catalog;
use crate::grind::reference_of;
use crate::limits::{Limits, Meter, Stop};
use crate::project::{Loaded, Step};
use crate::{binary, build, tools};

/// How often the permuter's directory is read for new compiles and outputs.
const POLL: Duration = Duration::from_millis(50);

/// Source extensions the permuter can parse.
const C_SOURCES: &[&str] = &["c", "cc", "cpp", "cxx"];

/// What `rbit permute` permutes.
#[derive(Debug)]
pub(crate) struct Request<'a> {
    pub(crate) step: &'a str,
    pub(crate) symbol: &'a str,
    pub(crate) reference_object: Option<&'a Path>,
    /// Run the permuter even when the function is not a near miss.
    pub(crate) force: bool,
    pub(crate) limits: Limits,
}

/// What a permuter run found.
#[derive(Debug, Serialize)]
pub(crate) struct Outcome {
    pub(crate) step: String,
    pub(crate) symbol: String,
    /// Whether the step as it is builds a near miss of the function.
    pub(crate) near: bool,
    /// Whether the step already matches, so nothing ran.
    pub(crate) already_matches: bool,
    /// Compiles the permuter ran.
    pub(crate) tried: usize,
    /// The lowest score among the permuter's outputs.
    pub(crate) best: Option<u64>,
    /// The output source whose rebuild matches the reference.
    pub(crate) found: Option<PathBuf>,
    /// The permuter's directory: its inputs, outputs and `permuter.log`.
    pub(crate) dir: Option<PathBuf>,
    /// Why the run ended without a match; `None` when it found one or already matched.
    pub(crate) stop: Option<Stop>,
    pub(crate) limits: Limits,
}

/// Gates the function, then runs the permuter on it within `request.limits`.
pub(crate) fn permute(loaded: &Loaded, request: &Request<'_>) -> Result<Outcome> {
    let step = loaded.step(request.step)?;
    let reference_object = reference_of(step, request.reference_object)?;
    let input = source_of(step)?;
    let reference = fs::read(loaded.root.join(reference_object))
        .with_context(|| format!("cannot read {}", reference_object.display()))?;
    let wanted = binary::function(&reference, request.symbol).context("in the reference object")?;
    let root = loaded.state().join("permute");
    let built = compile(loaded, request.step, None, &root.join("check"))?;
    let judge = Judge::open(loaded)?;
    let scored = judge
        .grade(&reference, &built, request.symbol, step.isa())?
        .context("the score names no function")?;
    let mut outcome = Outcome {
        step: request.step.into(),
        symbol: request.symbol.into(),
        near: scored.near(),
        // The same bytes do not match where a verdict hook demotes them.
        already_matches: scored.hook.is_none()
            && binary::function(&built, request.symbol).is_ok_and(|got| got == wanted),
        tried: 0,
        best: None,
        found: None,
        dir: None,
        stop: None,
        limits: request.limits,
    };
    if outcome.already_matches {
        return Ok(outcome);
    }
    if !outcome.near && !request.force {
        outcome.stop = Some(Stop::Gate);
        return Ok(outcome);
    }
    let dir = root.join(request.symbol);
    prepare(loaded, request, &input, &dir, &reference)?;
    outcome.dir = Some(dir.clone());
    let (stop, tried) = run(&dir, request.limits)?;
    outcome.tried = tried;
    let outputs = outputs(&dir)?;
    outcome.best = outputs.iter().map(|(score, _)| *score).min();
    for (_, source) in outputs.iter().filter(|(score, _)| *score == 0) {
        let rebuilt = compile(loaded, request.step, Some(source), &root.join("check"))?;
        let demoted = judge
            .grade(&reference, &rebuilt, request.symbol, step.isa())?
            .is_some_and(|graded| graded.hook.is_some());
        if !demoted && binary::function(&rebuilt, request.symbol).is_ok_and(|got| got == wanted) {
            outcome.found = Some(source.clone());
            return Ok(outcome);
        }
    }
    outcome.stop = Some(stop);
    Ok(outcome)
}

/// The one C source the step compiles, as a `source/` input.
pub(crate) fn source_of(step: &Step) -> Result<String> {
    ensure!(
        step.inputs.iter().all(|input| input.starts_with("source/")),
        "step {} reads earlier outputs; permute a compile step",
        step.id
    );
    let sources: Vec<&String> = step
        .inputs
        .iter()
        .filter(|input| {
            Path::new(input).extension().is_some_and(|extension| {
                C_SOURCES
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            })
        })
        .collect();
    match sources.as_slice() {
        [one] => Ok((*one).clone()),
        _ => bail!(
            "step {} compiles {} C sources; the permuter needs exactly one",
            step.id,
            sources.len()
        ),
    }
}

/// Compiles step `step_id` in a stage at `stage_root`, with `candidate` in place of
/// its C source when given, and returns the object it writes.
pub(crate) fn compile(
    loaded: &Loaded,
    step_id: &str,
    candidate: Option<&Path>,
    stage_root: &Path,
) -> Result<Vec<u8>> {
    let step = loaded.step(step_id)?;
    let object = step.object()?;
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    let (stage, headers) = build::stage(loaded, &compiler, stage_root)?;
    if let Some(candidate) = candidate {
        let input = source_of(step)?;
        let staged = stage.source().join(input.trim_start_matches("source/"));
        fs::copy(candidate, &staged)
            .with_context(|| format!("cannot stage {}", candidate.display()))?;
    }
    // The cache keys a step on the project's sources, which a candidate replaces.
    let receipt = build::run_step(
        loaded,
        &catalog,
        &compiler,
        &stage,
        step,
        &headers,
        candidate.is_none(),
    );
    let built = receipt.and_then(|_| Ok(fs::read(stage.build().join(object))?));
    stage.finish();
    built
}

/// Writes the permuter's inputs to `dir`, replacing an earlier run's.
fn prepare(
    loaded: &Loaded,
    request: &Request<'_>,
    input: &str,
    dir: &Path,
    reference: &[u8],
) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    fs::create_dir_all(dir)?;
    fs::copy(
        loaded.root.join(input.trim_start_matches("source/")),
        dir.join("base.c"),
    )
    .with_context(|| format!("cannot read {input}"))?;
    fs::write(dir.join("target.o"), reference)?;
    fs::write(dir.join("function.txt"), request.symbol)?;
    let rbit = std::env::current_exe().context("cannot find the rbit executable")?;
    // The permuter calls `compile.sh <input.c> -o <output.o>` with absolute paths.
    let script = format!(
        "#!/bin/sh\nprintf . >> {attempts}\nexec {rbit} --quiet permute-compile --step {step} {root} \"$1\" \"$3\"\n",
        attempts = quoted(&dir.join("attempts")),
        rbit = quoted(&rbit),
        step = quoted(Path::new(request.step)),
        root = quoted(&loaded.root),
    );
    let compile = dir.join("compile.sh");
    fs::write(&compile, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&compile, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// `path` quoted for `sh`.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

/// Runs the permuter on `dir` until it exits or a limit stops it, and returns why
/// it ended and how many compiles it ran.
fn run(dir: &Path, limits: Limits) -> Result<(Stop, usize)> {
    let catalog = Catalog::load()?;
    let installed = tools::install(&catalog, "decomp-permuter")?;
    let program = tools::command(&installed, Some("permuter"))?;
    let log = File::create(dir.join("permuter.log"))?;
    let mut command = tools::launch(&program);
    // Its own process group, so a stop reaches the compiles it started too.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .arg(dir)
        .args(["--stop-on-zero", "--best-only", "--quiet"])
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    let mut meter = Meter::new(limits);
    let mut seen = 0;
    loop {
        let exited = child.try_wait()?;
        let tried = attempts(dir);
        let best = outputs(dir)?.iter().map(|(score, _)| *score).min();
        for _ in seen..tried {
            meter.record(best);
        }
        seen = seen.max(tried);
        if let Some(status) = exited {
            ensure!(
                status.success(),
                "decomp-permuter exited with {status}; see {}",
                dir.join("permuter.log").display()
            );
            return Ok((Stop::Exhausted, tried));
        }
        if let Some(stop) = meter.limit() {
            end(&mut child)?;
            return Ok((stop, attempts(dir)));
        }
        thread::sleep(POLL);
    }
}

/// Kills the permuter and every process in its group, so no compile it started
/// writes to its directory after this returns, and reaps it.
fn end(child: &mut Child) -> Result<()> {
    #[cfg(unix)]
    {
        // The unreaped leader keeps the group id valid; `std` has no `killpg`
        // and the crate denies `unsafe`, so the POSIX `kill` utility sends it.
        let status = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdin(Stdio::null())
            .status()
            .context("cannot run kill")?;
        ensure!(
            status.success(),
            "kill exited with {status} stopping the permuter"
        );
    }
    #[cfg(not(unix))]
    child.kill()?;
    child.wait()?;
    Ok(())
}

/// Compiles started so far: `compile.sh` appends one byte per compile.
fn attempts(dir: &Path) -> usize {
    fs::metadata(dir.join("attempts"))
        .map_or(0, |meta| usize::try_from(meta.len()).unwrap_or(usize::MAX))
}

/// The permuter's outputs as `(score, source.c)`, read from each
/// `output-*/score.txt`; an output still being written is skipped.
fn outputs(dir: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let named = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("output-"));
        let source = path.join("source.c");
        if !named || !source.is_file() {
            continue;
        }
        if let Ok(text) = fs::read_to_string(path.join("score.txt"))
            && let Ok(score) = text.trim().parse()
        {
            found.push((score, source));
        }
    }
    found.sort();
    Ok(found)
}
