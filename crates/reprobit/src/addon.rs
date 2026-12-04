//! Add-ons: catalog tools of kind `addon` that rewrite a step's object after
//! it compiles and propose rewrites to `rbit grind`, so the community can
//! extend `ReproBit` for one compiler, such as MSVC 4.x, without a release.
//!
//! An add-on is the `init.lua` its catalog entry pins by SHA-256. The host runs
//! it in-process in the sandbox of [`crate::script`]: the script's `propose`
//! returns candidate rewrites and the host certifies and applies each one, the
//! rewrites of a step run in the host, and whether a function is equivalent to
//! its reference is decided by the host, for an add-on whose catalog entry sets
//! `equivalent`.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use crate::catalog::{Catalog, Tool};
use crate::project::Loaded;
use crate::script::{Limits, Script};
use crate::{digest, tools};

mod lua;
mod source;
mod symbols;
mod variants;
mod verdict;

pub(crate) use lua::Report;
pub(crate) use source::Hooks as SourceHooks;
pub(crate) use symbols::read_map;
pub(crate) use variants::Proposer;
pub(crate) use verdict::{Judge, Reference};

/// The file an add-on's script must be.
const ENTRY: &str = "init.lua";

/// The source of the add-on `tool` installed at `root`, once it hashes to the catalog's pin.
///
/// # Errors
///
/// When the catalog entry names no `init.lua` or no pin for it, the script cannot
/// be read, or its SHA-256 differs from the pin.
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

/// An installed add-on the project lists, whose script has matched its pin.
pub(crate) struct Addon {
    id: String,
    source: Vec<u8>,
    limits: Limits,
    /// The install's content digest, so a changed add-on invalidates the cache.
    pub(crate) tree: String,
    /// The catalog entry sets `equivalent`: the host proves functions equivalent for it.
    pub(crate) proves: bool,
}

impl Addon {
    /// Opens add-on `id`, which `toolchain.tools` must list.
    ///
    /// # Errors
    ///
    /// When the add-on is not listed or installed, is not of kind `addon`, or its
    /// script is missing, unpinned or differs from its pin.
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
        let source = read_script(&installed.tool, &installed.root)
            .with_context(|| format!("add-on {id}"))?;
        Ok(Self {
            id: id.to_owned(),
            source,
            limits: Limits::default(),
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

    /// The add-on, with each call of its script bounded by `limits`.
    pub(crate) fn with_limits(self, limits: Limits) -> Self {
        Self { limits, ..self }
    }

    /// The add-on's script, loaded under its limits.
    fn script(&self) -> Result<Script> {
        Ok(Script::load(&self.source, ENTRY, self.limits)?)
    }

    /// The add-on's catalog id.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Rewrites `object` in place, once the checker accepts every rewrite of `args`.
    ///
    /// # Errors
    ///
    /// When the object cannot be read or written, or the checker refuses a rewrite.
    pub(crate) fn rewrite(object: &Path, args: &[String]) -> Result<()> {
        let bytes =
            fs::read(object).with_context(|| format!("cannot read {}", object.display()))?;
        let rewritten = lua::apply(&bytes, args)?;
        fs::write(object, rewritten).with_context(|| format!("cannot write {}", object.display()))
    }

    /// What the script proposes for `symbol`: the rewrites the checker accepts, each with
    /// the object it makes, and the ones it refuses.
    ///
    /// # Errors
    ///
    /// When an object cannot be read, the script fails or stops at a limit (the error
    /// is then a [`crate::script::Halt`]), or returns something other than a list of
    /// argument lists.
    pub(crate) fn propose(&self, built: &Path, reference: &Path, symbol: &str) -> Result<Report> {
        let read =
            |path: &Path| fs::read(path).with_context(|| format!("cannot read {}", path.display()));
        let script = Script::load(&self.source, ENTRY, self.limits)?;
        lua::propose(&script, &read(built)?, &read(reference)?, symbol)
            .with_context(|| format!("add-on {}", self.id))
    }

    /// Whether the checker proves `symbol` in `built` computes what it does in `reference`.
    ///
    /// # Errors
    ///
    /// When an object cannot be read, or `symbol` is not in one of them.
    pub(crate) fn equivalent(built: &Path, reference: &Path, symbol: &str) -> Result<bool> {
        let read =
            |path: &Path| fs::read(path).with_context(|| format!("cannot read {}", path.display()));
        Ok(reprobit_check::equivalent(&read(built)?, &read(reference)?, symbol)?.is_none())
    }
}

#[cfg(test)]
mod tests;
