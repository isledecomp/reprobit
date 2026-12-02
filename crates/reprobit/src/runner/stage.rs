//! The stage directory: its layout on the host and how logical roots map onto it.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use super::container::ensure_image;
use super::prefix::{link, unlink};
use super::{MOUNT, Mode};
use crate::project::Paths;

/// A prepared stage for one build.
#[derive(Debug)]
pub(crate) struct Stage {
    /// Host directory holding `build/` and the temporary directory.
    pub(crate) root: PathBuf,
    pub(super) toolchain: PathBuf,
    pub(super) paths: Paths,
    pub(super) mode: Mode,
    pub(super) logs: PathBuf,
}

/// The part of a logical root below its drive or leading slash: `R:\source`
/// becomes `source`.
pub(super) fn below_root(logical: &str) -> String {
    let rest = logical.split_once(':').map_or(logical, |(_, rest)| rest);
    rest.trim_start_matches(['\\', '/']).replace('\\', "/")
}

pub(super) fn drive(paths: &Paths) -> Result<char> {
    let letter = paths
        .source
        .chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic() && paths.source[1..].starts_with(':'));
    let letter = letter.context("Win32 compilers need DOS logical paths such as R:\\source")?;
    for path in [&paths.build, &paths.toolchain, &paths.temp] {
        ensure!(
            path.to_ascii_uppercase()
                .starts_with(&format!("{}:", letter.to_ascii_uppercase())),
            "all logical paths must share one drive"
        );
    }
    Ok(letter.to_ascii_lowercase())
}

impl Stage {
    /// Creates `root` with an empty build tree, copies `sources` (project
    /// paths relative to `project`) into it, and attaches the toolchain.
    pub(crate) fn create(
        root: &Path,
        project: &Path,
        sources: &[String],
        toolchain: &Path,
        paths: &Paths,
        mode: Mode,
        state: &Path,
    ) -> Result<Self> {
        fs::create_dir_all(root)?;
        for logical in [&paths.build, &paths.temp] {
            fs::create_dir_all(root.join(below_root(logical)))?;
        }
        let source = root.join(below_root(&paths.source));
        if source.symlink_metadata().is_ok() {
            fs::remove_dir_all(&source)?;
        }
        for relative in sources {
            let to = source.join(relative);
            fs::create_dir_all(to.parent().context("source path")?)?;
            fs::copy(project.join(relative), &to)
                .with_context(|| format!("cannot stage {relative}"))?;
        }
        let stage = Self {
            root: root.to_path_buf(),
            toolchain: toolchain.to_path_buf(),
            paths: paths.clone(),
            mode,
            logs: state.join("logs"),
        };
        stage.attach()?;
        Ok(stage)
    }

    /// Makes the stage ready to run `toolchain` under `mode`: links the
    /// toolchain in (a container mounts it instead), and sets up what the
    /// runner needs, such as the Wine prefix or the Wine image.
    pub(super) fn attach(&self) -> Result<()> {
        let attached = self.root.join(below_root(&self.paths.toolchain));
        if matches!(self.mode, Mode::Docker { .. }) {
            // The container mounts the toolchain there; a link or mount point
            // left by an earlier run must not join the streamed stage.
            unlink(&attached)?;
        } else {
            link(&self.toolchain, &attached)?;
        }
        if let Mode::Wine(_) = &self.mode {
            let state = self
                .logs
                .parent()
                .context("the stage has no state directory")?;
            self.wine_prefix(state)?;
        }
        if let Mode::Docker {
            cli, windows: true, ..
        } = &self.mode
        {
            ensure_image(cli)?;
        }
        Ok(())
    }

    /// The same stage seen through another toolchain and runner.
    pub(super) fn viewed(&self, toolchain: &Path, mode: Mode) -> Self {
        Self {
            root: self.root.clone(),
            toolchain: toolchain.to_path_buf(),
            paths: self.paths.clone(),
            mode,
            logs: self.logs.clone(),
        }
    }

    /// The host directory behind the build root.
    pub(crate) fn build(&self) -> PathBuf {
        self.root.join(below_root(&self.paths.build))
    }

    /// The roots the compiler sees.
    pub(crate) fn paths(&self) -> &Paths {
        &self.paths
    }

    /// The runner in use.
    pub(crate) fn mode(&self) -> &Mode {
        &self.mode
    }

    /// The declared spelling of the root named `name` (`SOURCE`, `BUILD`,
    /// `TOOLCHAIN`, or `TEMP`).
    pub(super) fn root_spelling(&self, name: &str) -> &str {
        match name {
            "SOURCE" => &self.paths.source,
            "BUILD" => &self.paths.build,
            "TOOLCHAIN" => &self.paths.toolchain,
            _ => &self.paths.temp,
        }
    }

    /// The compiler-visible spelling of the root named `name` for a program
    /// started in `from`, a stage directory below the stage root.
    pub(super) fn logical(&self, name: &str, mode: &Mode, from: &str) -> String {
        let logical = self.root_spelling(name);
        if mode.dos() {
            return logical.to_owned();
        }
        let below = below_root(logical);
        if matches!(mode, Mode::Docker { .. }) {
            return format!("{MOUNT}/{below}");
        }
        // Relative to the step's working directory: identical on every
        // machine, and never mistaken for a `/x` switch by DOS-style command
        // lines.
        let depth = from.split('/').filter(|part| !part.is_empty()).count();
        let up = vec![".."; depth].join("/");
        if below.is_empty() {
            up
        } else {
            format!("{up}/{below}")
        }
    }

    /// Expands `${SOURCE}`, `${BUILD}`, `${TOOLCHAIN}`, `${TEMP}`, and
    /// `${TOOLCHAIN_ROOTED}` (the toolchain root without its drive, the
    /// spelling classic MSVC environments use).
    pub(crate) fn expand(&self, text: &str, mode: &Mode, from: &str) -> String {
        let toolchain = self.logical("TOOLCHAIN", mode, from);
        let rooted = toolchain
            .split_once(':')
            .map_or(toolchain.as_str(), |(_, rest)| rest)
            .to_owned();
        text.replace("${TOOLCHAIN_ROOTED}", &rooted)
            .replace("${SOURCE}", &self.logical("SOURCE", mode, from))
            .replace("${BUILD}", &self.logical("BUILD", mode, from))
            .replace("${TOOLCHAIN}", &toolchain)
            .replace("${TEMP}", &self.logical("TEMP", mode, from))
    }
}
