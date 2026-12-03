//! Project templates: catalog tools of kind `template` that hold a `reprobit.toml` skeleton for
//! one compiler and platform, so no compiler or platform fact lives in this crate.

use std::fs;
use std::path::{Component, Path};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::catalog::Catalog;
use crate::tools;

/// The catalog kind of a template.
const KIND: &str = "template";
/// The project skeleton a template holds.
const SKELETON: &str = "reprobit.toml";
/// What `rbit onboard` reads from a template and does not copy.
const SETTINGS: &str = "template.toml";

/// The `template.toml` of a template.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Settings {
    /// `splat` or `dtk`: replaces the splitter the catalog names for the binary's platform.
    pub(crate) splitter: Option<String>,
    /// Replaces splat's `compiler` option the catalog names for the compiler.
    pub(crate) splat_compiler: Option<String>,
}

/// An installed template.
#[derive(Debug)]
pub(crate) struct Template {
    /// The `reprobit.toml` skeleton: everything but the name and the targets.
    pub(crate) skeleton: String,
    pub(crate) settings: Settings,
    /// Every other file, as its path in the project and its bytes.
    pub(crate) files: Vec<(String, Vec<u8>)>,
}

impl Template {
    /// Installs template `id` and reads its files, each of which the install has checked
    /// against its pinned SHA-256.
    ///
    /// # Errors
    ///
    /// When `id` is not a catalog template, cannot be installed, lacks `reprobit.toml` or
    /// `template.toml`, holds a file outside its own directory, or sets an unknown splitter.
    pub(crate) fn load(catalog: &Catalog, id: &str) -> Result<Self> {
        let kind = &catalog.get(id)?.kind;
        ensure!(
            kind == KIND,
            "{id} is a {kind}, not a template; see `rbit tool list --kind {KIND}`"
        );
        let installed = tools::install(catalog, id)?;
        let read = |name: &str| {
            fs::read(installed.root.join(name))
                .with_context(|| format!("template {id}: cannot read {name}"))
        };
        let skeleton = String::from_utf8(read(SKELETON)?)
            .with_context(|| format!("template {id}: {SKELETON} is not UTF-8"))?;
        let settings = String::from_utf8(read(SETTINGS)?)
            .with_context(|| format!("template {id}: {SETTINGS} is not UTF-8"))?;
        let settings: Settings = toml::from_str(&settings)
            .with_context(|| format!("template {id}: {SETTINGS} is invalid"))?;
        if let Some(splitter) = &settings.splitter
            && !matches!(splitter.as_str(), "splat" | "dtk")
        {
            bail!("template {id}: splitter {splitter:?} is neither splat nor dtk");
        }
        let mut files = Vec::new();
        for name in installed.tool.verify.keys() {
            if name == SKELETON || name == SETTINGS {
                continue;
            }
            ensure!(
                Path::new(name)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
                "template {id}: {name} leaves the project directory"
            );
            files.push((name.clone(), read(name)?));
        }
        Ok(Self {
            skeleton,
            settings,
            files,
        })
    }
}
