//! The Wine prefix, the `subst` drive, and the cleanup around them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Result, ensure};

use super::Mode;
use super::stage::{Stage, drives};
use crate::ui;

impl Stage {
    pub(super) fn prefix(&self) -> PathBuf {
        self.logs.with_file_name("wine")
    }

    /// Makes the project's Wine prefix once, then leaves it with exactly two
    /// drives: `c:` and the stage, under each letter the paths use. Dropping
    /// `z:` hides the host filesystem.
    pub(super) fn wine_prefix(&self, state: &Path) -> Result<()> {
        let Mode::Wine(wine) = &self.mode else {
            return Ok(());
        };
        let prefix = state.join("wine");
        let devices = prefix.join("dosdevices");
        if !devices.join("c:").exists() {
            ui::note("Creating a private Wine prefix (first run only)");
            let status = Command::new(wine)
                .args(["wineboot", "--init"])
                .env("WINEPREFIX", &prefix)
                .env("WINEDEBUG", "-all")
                .env(
                    "WINEDLLOVERRIDES",
                    "winemenubuilder.exe=d;mscoree=d;mshtml=d",
                )
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?;
            ensure!(
                status.success() && devices.join("c:").exists(),
                "wineboot could not create {}",
                prefix.display()
            );
        }
        let letters = drives(&self.paths)?;
        for entry in fs::read_dir(&devices)? {
            let entry = entry?;
            if entry.file_name() != "c:" {
                fs::remove_file(entry.path()).or_else(|_| fs::remove_dir_all(entry.path()))?;
            }
        }
        for letter in letters {
            link(&self.root, &devices.join(format!("{letter}:")))?;
        }
        Ok(())
    }

    /// Maps the stage to its drive letter for the life of the returned guard.
    pub(super) fn subst(&self) -> Result<Option<SubstGuard>> {
        if !matches!(self.mode, Mode::Subst) {
            return Ok(None);
        }
        let mut guard = SubstGuard(Vec::new());
        for letter in drives(&self.paths)? {
            let drive = format!("{}:", letter.to_ascii_uppercase());
            // A mapping left by an interrupted run would block the letter.
            best_effort(Command::new("subst").args([&drive, "/D"]));
            let status = Command::new("subst")
                .arg(&drive)
                .arg(&self.root)
                .stdout(ui::child_output())
                .status()?;
            ensure!(
                status.success(),
                "subst could not map {drive}; is the letter in use?"
            );
            guard.0.push(drive);
        }
        Ok(Some(guard))
    }

    /// Stops the stage's Wine server so no process outlives the build.
    pub(crate) fn finish(&self) {
        if let Mode::Wine(wine) = &self.mode {
            let server = wine.with_file_name("wineserver");
            let server = if server.is_file() {
                server
            } else {
                PathBuf::from("wineserver")
            };
            best_effort(
                Command::new(server)
                    .arg("-k")
                    .env("WINEPREFIX", self.prefix()),
            );
        }
    }
}

/// Removes the `subst` drives it holds on drop, including those mapped
/// before a later one failed.
#[derive(Debug)]
pub(super) struct SubstGuard(Vec<String>);

impl Drop for SubstGuard {
    fn drop(&mut self) {
        for drive in &self.0 {
            best_effort(Command::new("subst").args([drive, "/D"]));
        }
    }
}

/// Runs a cleanup command whose failure leaves nothing worse than before,
/// so it is only reported.
pub(super) fn best_effort(command: &mut Command) {
    if let Err(error) = command.stdout(Stdio::null()).stderr(Stdio::null()).status() {
        ui::note(&format!(
            "cleanup {} did not run: {error}",
            command.get_program().to_string_lossy()
        ));
    }
}

/// Removes the link, file, or empty directory at `at`, if any.
pub(super) fn unlink(at: &Path) -> Result<()> {
    if at.symlink_metadata().is_ok() {
        fs::remove_file(at).or_else(|_| fs::remove_dir(at))?;
    }
    Ok(())
}

/// Points `at` to `target`: a symlink on Unix, a junction on Windows.
pub(super) fn link(target: &Path, at: &Path) -> Result<()> {
    unlink(at)?;
    if let Some(parent) = at.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at)?;
    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(at)
            .arg(target)
            .stdout(Stdio::null())
            .status()?;
        ensure!(status.success(), "cannot link {}", at.display());
    }
    Ok(())
}
