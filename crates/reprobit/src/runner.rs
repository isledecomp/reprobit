//! Running producer commands so they see the same paths on every machine.
//!
//! A stage directory holds a copy of the declared sources, the build output,
//! and a temporary directory; the compiler is attached as `toolchain`. The
//! whole stage appears to the compiler under the project's logical roots: a
//! private Wine drive, a `subst` drive on Windows, or a fixed mount inside a
//! container. A compiler that writes paths into its output therefore writes
//! the same bytes everywhere, and since only declared inputs are copied in,
//! it can never read the reference binary.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::tools::{self, on_path};

mod container;
mod prefix;
mod stage;

pub(crate) use container::WINE_IMAGE;
use container::daemon_ready;
pub(crate) use stage::Stage;

/// Where the stage is mounted inside a container.
const MOUNT: &str = "/r";

/// How one command is launched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Directly on this machine, with host paths.
    Host,
    /// Under Wine with a private prefix whose only extra drive is the stage.
    Wine(PathBuf),
    /// Under wibo, the small Win32 loader decomp.me uses.
    Wibo(PathBuf),
    /// In a container through `docker` (`OrbStack`, Docker Desktop, `Colima`) or `podman`.
    Docker {
        cli: PathBuf,
        windows: bool,
        platform: &'static str,
    },
    /// On Windows, with the stage mounted as a drive letter by `subst`.
    Subst,
}

impl Mode {
    /// Picks how to run a tool that `runs` on the given platform.
    /// `choice` is the project's `runner` setting.
    pub(crate) fn pick(runs: &str, choice: &str) -> Result<Self> {
        let docker = || {
            // Win32 programs run under i386 Wine, so they share the i386 platform.
            let platform = if matches!(runs, "windows" | "linux-i386") {
                "linux/386"
            } else {
                "linux/amd64"
            };
            on_path("docker")
                .or_else(|| on_path("podman"))
                .map(|cli| Self::Docker {
                    cli,
                    windows: runs == "windows",
                    platform,
                })
        };
        let wibo = || {
            let catalog = crate::catalog::Catalog::load().ok()?;
            let installed = tools::find(&catalog, "wibo").ok()??;
            tools::command(&installed, None).ok().map(Self::Wibo)
        };
        let picked = match (choice, runs) {
            ("native", _) | (_, "host") => Some(Self::Host),
            ("wine", _) => on_path("wine").map(Self::Wine),
            ("wibo", _) => wibo(),
            ("docker", _) => docker(),
            ("auto", "windows") if cfg!(windows) => Some(Self::Subst),
            ("auto", "windows") => on_path("wine")
                .map(Self::Wine)
                .or_else(wibo)
                .or_else(docker),
            ("auto", "linux-x86_64" | "linux-i386")
                if cfg!(all(target_os = "linux", target_arch = "x86_64")) =>
            {
                Some(Self::Host)
            }
            ("auto", "linux-x86_64" | "linux-i386") => docker(),
            ("auto", other) => bail!("unknown platform `{other}` for a tool's `runs`"),
            (other, _) => {
                bail!("unknown runner `{other}`; use auto, native, wine, wibo, or docker")
            }
        };
        picked.with_context(|| match runs {
            "windows" => "this tool is a Win32 program: install Wine (`brew install --cask wine-stable`, \
                          `apt install wine`), run `rbit tool install wibo`, or start Docker/OrbStack"
                .to_owned(),
            _ => format!("this tool runs on {runs}: start Docker or OrbStack, or use a {runs} machine"),
        })
    }

    /// Fails when the runner was found but cannot run anything yet, such as a
    /// container CLI whose daemon is stopped.
    pub(crate) fn ready(&self) -> Result<()> {
        match self {
            Self::Docker { cli, .. } => daemon_ready(cli),
            _ => Ok(()),
        }
    }

    /// A short name for reports.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Host => "native",
            Self::Wine(_) => "wine",
            Self::Wibo(_) => "wibo",
            Self::Docker { .. } => "docker",
            Self::Subst => "subst",
        }
    }

    /// Whether the compiler sees DOS paths such as `R:\\build`.
    pub(crate) fn dos(&self) -> bool {
        matches!(
            self,
            Self::Wine(_) | Self::Subst | Self::Docker { windows: true, .. }
        )
    }
}

impl Stage {
    /// Runs `program` (a host path inside the toolchain, or any host tool when
    /// `inside_toolchain` is false) and returns its combined log.
    pub(crate) fn run(
        &self,
        id: &str,
        program: &Path,
        inside_toolchain: bool,
        args: &[String],
        env: &BTreeMap<String, String>,
    ) -> Result<String> {
        // Other catalog tools are host programs, so they get host paths.
        let mode = if inside_toolchain {
            &self.mode
        } else {
            &Mode::Host
        };
        let args: Vec<String> = args.iter().map(|arg| self.expand(arg, mode)).collect();
        let mut env: BTreeMap<String, String> = env
            .iter()
            .map(|(key, value)| (key.clone(), self.expand(value, mode)))
            .collect();
        let relative = program
            .strip_prefix(&self.toolchain)
            .ok()
            .filter(|_| inside_toolchain);
        let program_logical = relative.map_or_else(
            || program.to_string_lossy().into_owned(),
            |relative| {
                let joined = relative.to_string_lossy().replace('\\', "/");
                let root = self.logical("TOOLCHAIN", mode);
                if mode.dos() {
                    format!("{root}\\{}", joined.replace('/', "\\"))
                } else {
                    format!("{root}/{joined}")
                }
            },
        );
        let build = self.build();
        let mut command = match mode {
            Mode::Host => {
                let mut command = tools::launch(program);
                command.args(&args).current_dir(build);
                command
            }
            Mode::Subst => {
                let mut command = Command::new(&program_logical);
                command.args(&args).current_dir(&self.paths.build);
                command
            }
            Mode::Wine(wine) => {
                if let Some(path) = env.get("PATH").cloned() {
                    env.insert("WINEPATH".into(), path);
                    env.remove("PATH");
                }
                env.entry("WINEDEBUG".into())
                    .or_insert_with(|| "-all".into());
                env.insert(
                    "WINEPREFIX".into(),
                    self.prefix().to_string_lossy().into_owned(),
                );
                let mut command = Command::new(wine);
                command
                    .arg(&program_logical)
                    .args(&args)
                    .current_dir(&build);
                command
            }
            Mode::Wibo(wibo) => {
                let mut command = Command::new(wibo);
                command.arg(program).args(&args).current_dir(&build);
                command
            }
            Mode::Docker {
                cli,
                windows,
                platform,
            } => self.docker(cli, *windows, platform, &program_logical, &args, &env),
        };
        if !matches!(mode, Mode::Docker { .. }) {
            command.envs(&env);
        }
        let _drive = if inside_toolchain {
            self.subst()?
        } else {
            None
        };
        fs::create_dir_all(&self.logs)?;
        let output = if matches!(mode, Mode::Docker { .. }) {
            self.contained(command)
        } else {
            command.stdin(Stdio::null()).output().map_err(Into::into)
        }
        .with_context(|| format!("cannot start {program_logical}"))?;
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        fs::write(self.logs.join(format!("{id}.log")), &log)?;
        if !output.status.success() {
            let lines: Vec<&str> = log.lines().collect();
            bail!(
                "step {id} failed ({}) under {}:\n{}",
                output.status,
                mode.name(),
                lines[lines.len().saturating_sub(20)..].join("\n")
            );
        }
        Ok(log)
    }
}

#[cfg(test)]
mod tests;
