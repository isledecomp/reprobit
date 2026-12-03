//! Running a stage inside a container: the images, the daemon check, and the
//! tar stream that carries the stage in and the build tree out.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};

use super::child;
use super::prefix::best_effort;
use super::stage::{Roots, below_root, roots};
use super::{MOUNT, Stage};
use crate::ui;

/// The image `docker` runs Win32 compilers in, built on first use. Wine saves
/// the registry only when wineserver exits, so the build waits for it; a
/// prefix without one is set up again by every container, racing the compiler.
pub(crate) const WINE_IMAGE: &str = "reprobit-wine:2";
const WINE_DOCKERFILE: &str = "FROM i386/debian:bookworm-slim\n\
RUN apt-get update && apt-get install -y --no-install-recommends wine wine32 && rm -rf /var/lib/apt/lists/*\n\
ENV WINEDEBUG=-all WINEPREFIX=/wine\n\
RUN wineboot --init >/dev/null 2>&1 && wineserver -w && test -f /wine/system.reg && rm -f /wine/dosdevices/z:\n";
/// The image `docker` runs Linux compilers in, x86-64 and i386 alike. Pinned
/// by index digest so every machine runs the same loader and libc.
const LINUX_IMAGE: &str =
    "debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e";

/// The exit status Docker documents for an error in the daemon itself, such as
/// a container it could not keep.
const DAEMON_ERROR: i32 = 125;

/// One container run: the CLI, what it emulates, and the name it runs under.
pub(super) struct Container<'a> {
    pub(super) cli: &'a Path,
    pub(super) windows: bool,
    pub(super) platform: &'a str,
    pub(super) name: String,
}

impl Stage {
    /// Runs a container that reads the stage as a tar on stdin, writes the
    /// build tree back as a tar on stdout, and logs on stderr. VM file
    /// sharing on macOS can show a container a stale view of a
    /// host directory that changed between runs, so the writable stage never
    /// crosses a bind mount. Returns `None` when it ran past `limit`; the
    /// container named `name` is then killed too, since killing the client
    /// alone leaves it running.
    ///
    /// A client that exits [`DAEMON_ERROR`] lost its container to the daemon,
    /// so `again` builds the same run under a new name and it runs once more
    /// within what is left of `limit`.
    ///
    /// # Errors
    ///
    /// Fails when the stage cannot be archived or unpacked, or when the
    /// client exits [`DAEMON_ERROR`] on both runs of step `id`.
    pub(super) fn contained(
        &self,
        id: &str,
        container: &Container<'_>,
        command: Command,
        again: impl FnOnce(&Container<'_>) -> Command,
        limit: Duration,
    ) -> Result<Option<Output>> {
        let started = Instant::now();
        let mut stage = tar::Builder::new(Vec::new());
        stage.append_dir_all(".", &self.root)?;
        let stage = stage.into_inner()?;
        let Some(mut output) = attempt(container, command, &stage, limit)? else {
            return Ok(None);
        };
        if output.status.code() == Some(DAEMON_ERROR) {
            let retry = Container {
                name: name(),
                ..*container
            };
            let left = limit.saturating_sub(started.elapsed());
            let Some(second) = attempt(&retry, again(&retry), &stage, left)? else {
                return Ok(None);
            };
            output = second;
            ensure!(
                output.status.code() != Some(DAEMON_ERROR),
                "step {id}: container {} vanished, and so did the retry; the container client exited {DAEMON_ERROR}, a Docker daemon error",
                retry.name
            );
        }
        if !output.stdout.is_empty() {
            tar::Archive::new(output.stdout.as_slice()).unpack(&self.root)?;
        }
        output.stdout.clear();
        Ok(Some(output))
    }

    pub(super) fn docker(
        &self,
        container: &Container<'_>,
        from: &str,
        program: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
    ) -> Command {
        let Container {
            cli,
            windows,
            platform,
            name,
        } = container;
        let windows = *windows;
        let mut command = Command::new(cli);
        // POSIX roots of a Win32 compiler sit at their literal paths from the
        // container's `/`, which Wine reaches through `z:`; every other stage
        // sits at `MOUNT`.
        let posix = windows && roots(&self.paths).is_ok_and(|roots| roots == Roots::Posix);
        let base = if posix { "" } else { MOUNT };
        let mount = |host: &Path, inside: String, mode: &str| {
            format!("{}:{base}/{inside}:{mode}", host.display())
        };
        command.args([
            "run",
            "--rm",
            "--name",
            name.as_str(),
            "--platform",
            platform,
        ]);
        command.arg("-i");
        command.arg("-v").arg(mount(
            &self.toolchain,
            below_root(&self.paths.toolchain),
            "ro",
        ));
        for (key, value) in env {
            let key = if windows && key == "PATH" {
                "WINEPATH"
            } else {
                key
            };
            command.arg("-e").arg(format!("{key}={value}"));
        }
        // `$0` is the build tree below the mount and `$1` the step's working
        // directory; the program's output goes to stderr because stdout
        // carries the build tree back.
        let launch = if windows {
            command.arg(WINE_IMAGE);
            let letters = match roots(&self.paths) {
                Ok(Roots::Drives(letters)) => letters,
                _ => vec!['r'],
            };
            let links: Vec<String> = if posix {
                vec!["ln -sfn / /wine/dosdevices/z:".to_owned()]
            } else {
                letters
                    .iter()
                    .map(|letter| format!("ln -sfn {MOUNT} /wine/dosdevices/{letter}:"))
                    .collect()
            };
            format!("{} && wine", links.join(" && "))
        } else {
            command.arg(LINUX_IMAGE);
            String::new()
        };
        // `--no-overwrite-dir` keeps a stage's own `.` from changing `/`.
        let (at, extract) = if posix {
            ("/", "tar -x --no-overwrite-dir -f - -C /".to_owned())
        } else {
            (MOUNT, format!("tar -x -f - -C {MOUNT}"))
        };
        command.args(["sh", "-c"]).arg(format!(
            "{extract} && cd \"{base}/$1\" && shift && {launch} \"$@\" >&2; status=$?; \
             cd {at} && tar -c -f - \"$0\"; exit $status"
        ));
        command.arg(below_root(&self.paths.build)).arg(from);
        command.arg(program).args(args);
        command
    }
}

/// One run of the container client; `None` when it ran past `limit`, with
/// the container killed.
fn attempt(
    container: &Container<'_>,
    command: Command,
    stage: &[u8],
    limit: Duration,
) -> Result<Option<Output>> {
    let output = child::run(command, Some(stage.to_vec()), limit)?;
    if output.is_none() {
        best_effort(Command::new(container.cli).args(["kill", &container.name]));
    }
    Ok(output)
}

/// A container name no other run on this machine uses: this process and a
/// count of its containers.
pub(super) fn name() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!(
        "reprobit-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    )
}

/// How long `docker info` may take before the daemon counts as unreachable.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(15);

/// Asks the container CLI for its server version, which needs a running daemon.
pub(super) fn daemon_ready(cli: &Path) -> Result<()> {
    let mut child = Command::new(cli)
        .args(["info", "--format", "{{.ServerVersion}}"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot start {}", cli.display()))?;
    let deadline = Instant::now() + DAEMON_TIMEOUT;
    let reached = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    ensure!(
        reached,
        "{} is installed but its daemon is not reachable: start Docker or OrbStack, or install Wine or wibo",
        cli.display()
    );
    Ok(())
}

pub(super) fn ensure_image(cli: &Path) -> Result<()> {
    daemon_ready(cli)?;
    let present = Command::new(cli)
        .args(["image", "inspect", WINE_IMAGE])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if present.success() {
        return Ok(());
    }
    ui::note(&format!(
        "Building the {WINE_IMAGE} container image (first run only)"
    ));
    let mut child = Command::new(cli)
        .args(["build", "--platform", "linux/386", "-t", WINE_IMAGE, "-"])
        .stdin(Stdio::piped())
        .stdout(ui::child_output())
        .spawn()?;
    if let Some(stdin) = child.stdin.as_mut() {
        std::io::Write::write_all(stdin, WINE_DOCKERFILE.as_bytes())?;
    }
    drop(child.stdin.take());
    ensure!(
        child.wait()?.success(),
        "cannot build the {WINE_IMAGE} image"
    );
    Ok(())
}
