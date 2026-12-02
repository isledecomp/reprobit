//! Add-ons: catalog tools of kind `addon` that rewrite a step's object after
//! it compiles and propose rewrites to `rbit grind`, so the community can
//! extend `ReproBit` for one compiler, such as MSVC 4.x, without a release.
//! An add-on is a program in any language that answers two commands, run in
//! the project directory:
//!
//! - `<addon> rewrite <object> <args>…` edits the object in place, or exits
//!   non-zero with the reason on stderr.
//! - `<addon> propose <built> <reference> <symbol>` prints a JSON array of
//!   argument lists, each a rewrite that may make `symbol` in the built
//!   object match the reference.
//! - `<addon> equivalent <built> <reference> <symbol>`, for an add-on whose
//!   catalog entry sets `equivalent`, prints whether it proves `symbol` in
//!   the built object computes what the reference's does.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use anyhow::{Context, Result, ensure};
use reprobit_common::addon::{EQUIVALENT, PROPOSE, REWRITE};
use serde::Deserialize;

use crate::catalog::{Catalog, Tool};
use crate::project::Loaded;
use crate::{digest, tools};

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "grind calls the Lua path once a catalog add-on ships an init.lua"
    )
)]
mod lua;

/// The file an add-on's script must be.
const ENTRY: &str = "init.lua";

/// The source of the add-on `tool` installed at `root`, once it hashes to the catalog's pin.
///
/// # Errors
///
/// When the catalog entry names no `init.lua` or no pin for it, the script cannot
/// be read, or its SHA-256 differs from the pin.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "grind reads the script through this once it runs in-process"
    )
)]
fn read_script(tool: &Tool, root: &Path) -> Result<Vec<u8>> {
    ensure!(
        tool.entry.as_deref() == Some(ENTRY),
        "the add-on's catalog entry must set entry = \"{ENTRY}\""
    );
    let pin = tool
        .verify
        .get(ENTRY)
        .with_context(|| format!("the add-on's catalog entry has no SHA-256 pin for {ENTRY}"))?;
    let path = root.join(ENTRY);
    let source = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let actual = digest::bytes(&source);
    ensure!(
        actual == *pin,
        "{ENTRY} has SHA-256 {actual}, but the catalog pins {pin}"
    );
    Ok(source)
}

/// An installed add-on the project lists.
pub(crate) struct Addon {
    id: String,
    command: PathBuf,
    root: PathBuf,
    /// The install's content digest, so a changed add-on invalidates the cache.
    pub(crate) tree: String,
    /// The add-on answers `equivalent`.
    pub(crate) proves: bool,
}

/// The add-on's answer to `equivalent`; a refusal's reason is not needed here.
#[derive(Deserialize)]
struct Verdict {
    equivalent: bool,
}

impl Addon {
    /// Opens add-on `id`, which `toolchain.tools` must list.
    pub(crate) fn open(catalog: &Catalog, loaded: &Loaded, id: &str) -> Result<Self> {
        ensure!(
            loaded.project.toolchain.tools.iter().any(|tool| tool == id),
            "add-on {id} is not in toolchain.tools"
        );
        let installed = tools::find(catalog, id)?
            .with_context(|| format!("{id} is not installed; run `rbit setup`"))?;
        ensure!(
            installed.tool.kind == "addon",
            "{id} is a {}, not an add-on",
            installed.tool.kind
        );
        let name = installed.tool.bin.contains_key(id).then_some(id);
        Ok(Self {
            id: id.to_owned(),
            command: tools::command(&installed, name)?,
            root: loaded.root.clone(),
            tree: installed.receipt.tree,
            proves: installed.tool.equivalent,
        })
    }

    /// Every add-on the project lists.
    pub(crate) fn all(catalog: &Catalog, loaded: &Loaded) -> Result<Vec<Self>> {
        loaded
            .project
            .toolchain
            .tools
            .iter()
            .filter(|id| catalog.get(id).is_ok_and(|tool| tool.kind == "addon"))
            .map(|id| Self::open(catalog, loaded, id))
            .collect()
    }

    /// The add-on's catalog id.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Rewrites `object` in place.
    pub(crate) fn rewrite(&self, object: &Path, args: &[String]) -> Result<()> {
        self.run(
            &[
                &[REWRITE.as_ref(), object.as_os_str()][..],
                &args.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
            ]
            .concat(),
        )
        .map(drop)
    }

    /// The rewrites the add-on proposes for `symbol`.
    pub(crate) fn propose(
        &self,
        built: &Path,
        reference: &Path,
        symbol: &str,
    ) -> Result<Vec<Vec<String>>> {
        let output = self.run(&[
            PROPOSE.as_ref(),
            built.as_os_str(),
            reference.as_os_str(),
            symbol.as_ref(),
        ])?;
        serde_json::from_slice(&output.stdout).with_context(|| {
            format!(
                "add-on {} proposed something other than a JSON array of argument lists",
                self.id
            )
        })
    }

    /// Whether the add-on proves `symbol` in `built` computes what it does in `reference`.
    pub(crate) fn equivalent(&self, built: &Path, reference: &Path, symbol: &str) -> Result<bool> {
        let output = self.run(&[
            EQUIVALENT.as_ref(),
            built.as_os_str(),
            reference.as_os_str(),
            symbol.as_ref(),
        ])?;
        let verdict: Verdict = serde_json::from_slice(&output.stdout).with_context(|| {
            format!(
                "add-on {} answered equivalent with something other than {{\"equivalent\": bool}}",
                self.id
            )
        })?;
        Ok(verdict.equivalent)
    }

    fn run(&self, args: &[&std::ffi::OsStr]) -> Result<Output> {
        let output = tools::launch(&self.command)
            .args(args)
            .current_dir(&self.root)
            .output()
            .with_context(|| format!("cannot start add-on {}", self.id))?;
        ensure!(
            output.status.success(),
            "add-on {} failed: {}",
            self.id,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(output)
    }
}

#[cfg(test)]
mod tests;
