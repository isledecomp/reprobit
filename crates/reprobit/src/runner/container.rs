//! Running a stage inside a container: the images, the daemon check, and the
//! tar stream that carries the stage in and the build tree out.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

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

/// The client exit statuses behind a container that may have vanished: 125,
/// which Docker documents as an error in the daemon itself, and 137, the
/// status of a client whose container was killed or removed. Whether the
/// container is gone is told by `docker inspect`, since an out-of-memory kill
/// also exits 137 and leaves the container behind.
const MAYBE_VANISHED: [i32; 2] = [125, 137];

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
    /// The container runs without `--rm` and is removed here on every path.
    /// When the client exits one of [`MAYBE_VANISHED`] and `inspect` of the
    /// container then fails, it vanished: `again` builds the same run under a
    /// new name and it runs once more within what is left of `limit`.
    ///
    /// # Errors
    ///
    /// Fails when the stage cannot be archived or unpacked, or when the
    /// container of step `id` vanishes on both runs.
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
        let mut output = match attempt(container, command, &stage, limit)? {
            Attempt::TimedOut => return Ok(None),
            Attempt::Finished(output) => output,
            Attempt::Vanished => {
                let retry = Container {
                    name: name(),
                    ..*container
                };
                let left = limit.saturating_sub(started.elapsed());
                match attempt(&retry, again(&retry), &stage, left)? {
                    Attempt::TimedOut => return Ok(None),
                    Attempt::Finished(output) => output,
                    Attempt::Vanished => bail!(
                        "step {id}: container {} vanished, and so did the retry's; its client exited 125 or 137 and the container no longer exists",
                        retry.name
                    ),
                }
            }
        };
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
        command.args(["run", "--name", name.as_str(), "--platform", platform]);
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

/// How one run of the container client ended.
enum Attempt {
    /// It ran past the limit and was killed.
    TimedOut,
    /// Its container no longer exists after it exited one of [`MAYBE_VANISHED`].
    Vanished,
    Finished(Output),
}

/// One run of the container client. The container is removed on every path
/// but a vanished one, where nothing is left to remove.
fn attempt(
    container: &Container<'_>,
    command: Command,
    stage: &[u8],
    limit: Duration,
) -> Result<Attempt> {
    let Some(output) = child::run(command, Some(stage.to_vec()), limit)? else {
        best_effort(Command::new(container.cli).args(["kill", &container.name]));
        remove(container);
        return Ok(Attempt::TimedOut);
    };
    let uncertain = output
        .status
        .code()
        .is_some_and(|code| MAYBE_VANISHED.contains(&code));
    if uncertain && !exists(container)? {
        return Ok(Attempt::Vanished);
    }
    remove(container);
    Ok(Attempt::Finished(output))
}

/// Whether the container client still knows the container, by the exit status
/// of `inspect`.
fn exists(container: &Container<'_>) -> Result<bool> {
    let inspected = Command::new(container.cli)
        .args(["inspect", &container.name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("cannot start {}", container.cli.display()))?;
    Ok(inspected.success())
}

fn remove(container: &Container<'_>) {
    best_effort(Command::new(container.cli).args(["rm", "-f", &container.name]));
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

/// How long listing the containers may take before the sweep gives up.
const SWEEP_TIMEOUT: Duration = Duration::from_secs(15);

/// Removes the containers of `rbit` processes that no longer exist: those
/// named `reprobit-<pid>-<n>` whose pid is not live on this host, which a
/// killed `rbit` leaves behind. Best effort: a failed or stopped listing, or a
/// removal that fails, leaves the build unaffected.
pub(super) fn sweep_orphans(cli: &Path) {
    let mut command = Command::new(cli);
    command.args([
        "ps",
        "-a",
        "--filter",
        "name=^reprobit-",
        "--format",
        "{{.Names}}",
    ]);
    let Ok(Some(listed)) = child::run(command, None, SWEEP_TIMEOUT) else {
        return;
    };
    if !listed.status.success() {
        return;
    }
    for name in String::from_utf8_lossy(&listed.stdout).lines() {
        if orphan_pid(name.trim()).is_some_and(|pid| !is_live(pid)) {
            best_effort(Command::new(cli).args(["rm", "-f", name.trim()]));
        }
    }
}

/// The pid in a name made by [`name`], `reprobit-<pid>-<n>`; `None` for any
/// other name, which the sweep leaves alone.
fn orphan_pid(name: &str) -> Option<u32> {
    let (pid, count) = name.strip_prefix("reprobit-")?.split_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    (digits(pid) && digits(count)).then(|| pid.parse().ok())?
}

/// Whether a process with `pid` exists on this host, by `kill -0`, which sends
/// no signal. The crate denies `unsafe`, so the POSIX utility probes. Only
/// "No such process" counts as dead: a process of another user answers
/// "Operation not permitted", and any other failure leaves the state unknown,
/// so both count as live and the container stays.
fn is_live(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(probe) = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
        else {
            return true;
        };
        probe.status.success()
            || !String::from_utf8_lossy(&probe.stderr)
                .to_ascii_lowercase()
                .contains("no such process")
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// How long `docker info` may take before the daemon counts as unreachable.
const DAEMON_TIMEOUT: Duration = Duration::from_secs(15);

/// How long building an image may take when neither the project's
/// `image-timeout` nor `REPROBIT_IMAGE_TIMEOUT` says.
const IMAGE_TIMEOUT: u64 = 600;

/// Asks the container CLI for its server version, which needs a running daemon.
pub(super) fn daemon_ready(cli: &Path) -> Result<()> {
    let child = Command::new(cli)
        .args(["info", "--format", "{{.ServerVersion}}"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot start {}", cli.display()))?;
    let reached = waited(child, DAEMON_TIMEOUT)?.is_some_and(|status| status.success());
    ensure!(
        reached,
        "{} is installed but its daemon is not reachable: start Docker or OrbStack, or install Wine or wibo",
        cli.display()
    );
    Ok(())
}

/// The exit status of `child`, or `None` when it ran past `limit` and was killed.
fn waited(mut child: std::process::Child, limit: Duration) -> Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Seconds an image build may take: the project's `image-timeout`, else
/// `REPROBIT_IMAGE_TIMEOUT` (`env`), else [`IMAGE_TIMEOUT`].
pub(super) fn image_limit(project: Option<u64>, env: Option<&OsStr>) -> Result<u64> {
    if let Some(seconds) = project {
        return Ok(seconds);
    }
    let Some(env) = env else {
        return Ok(IMAGE_TIMEOUT);
    };
    env.to_str()
        .and_then(|text| text.parse().ok())
        .with_context(|| {
            format!(
                "REPROBIT_IMAGE_TIMEOUT is `{}`, not a whole number of seconds",
                env.display()
            )
        })
}

/// Builds the Wine image unless the client already has it. `image` is the
/// project's `image-timeout`.
pub(super) fn ensure_image(cli: &Path, image: Option<u64>) -> Result<()> {
    daemon_ready(cli)?;
    let limit = image_limit(image, std::env::var_os("REPROBIT_IMAGE_TIMEOUT").as_deref())?;
    let inspect = Command::new(cli)
        .args(["image", "inspect", WINE_IMAGE])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("cannot start {}", cli.display()))?;
    let Some(present) = waited(inspect, DAEMON_TIMEOUT)? else {
        bail!(
            "`{} image inspect {WINE_IMAGE}` did not answer within {} seconds and was stopped; check that the container daemon is responding",
            cli.display(),
            DAEMON_TIMEOUT.as_secs()
        );
    };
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
        .spawn()
        .with_context(|| format!("cannot start {}", cli.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, WINE_DOCKERFILE.as_bytes())?;
    }
    let Some(built) = waited(child, Duration::from_secs(limit))? else {
        bail!(
            "building the {WINE_IMAGE} image ran longer than {limit} seconds and was stopped; raise `[toolchain] image-timeout` or REPROBIT_IMAGE_TIMEOUT if it needs longer"
        );
    };
    ensure!(built.success(), "cannot build the {WINE_IMAGE} image");
    Ok(())
}
