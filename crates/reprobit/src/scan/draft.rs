//! A `reprobit.toml` proposed from a scan: the catalog compilers for the file's platform that
//! match a compiler the file names, and one target whose reference is the file itself.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use super::names::Compiler;
use crate::catalog::Catalog;

/// The proposed project.
#[derive(Debug, Serialize)]
pub(crate) struct Draft {
    pub(crate) name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) platform: Option<&'static str>,
    /// The first candidate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) compiler: Option<String>,
    /// Catalog compilers for the platform whose family and version a named compiler matches.
    pub(crate) candidates: Vec<String>,
    /// The `reprobit.toml` text.
    pub(crate) toml: String,
    /// The `[[target]]` table of `toml`.
    #[serde(skip)]
    target: String,
    /// The file name the target's artifact has.
    #[serde(skip)]
    artifact: String,
}

impl Draft {
    /// The `reprobit.toml` text with `skeleton`, a template's, in place of the drafted
    /// toolchain. The `[[target]]` is live when a `[[step]]` of `skeleton` writes its artifact
    /// and commented out otherwise, as `rbit setup` refuses a target no step writes.
    pub(crate) fn toml_from(&self, skeleton: &str) -> String {
        let produced = skeleton
            .parse::<toml::Table>()
            .ok()
            .and_then(|table| table.get("step").and_then(toml::Value::as_array).cloned())
            .is_some_and(|steps| {
                steps.iter().any(|step| {
                    step.get("outputs")
                        .and_then(toml::Value::as_array)
                        .is_some_and(|outputs| {
                            outputs
                                .iter()
                                .any(|output| output.as_str() == Some(self.artifact.as_str()))
                        })
                })
            });
        let target = if produced {
            self.target.clone()
        } else {
            let mut commented = format!(
                "# No step writes {artifact} yet, and `rbit setup` refuses a target that no step\n\
                 # writes. Uncomment this once a [[step]] lists {artifact} in `outputs`.\n",
                artifact = self.artifact
            );
            for line in self.target.lines() {
                commented.push_str("# ");
                commented.push_str(line);
                commented.push('\n');
            }
            commented
        };
        format!("name = {}\n\n{skeleton}\n{target}", quote(&self.name))
    }
}

/// `name` is a build of `compiler`: it holds a stem of its family and its version, with or
/// without the dots, as the catalog spells versions both ways (`gcc2.95.2`, `mwcc_233_144`).
/// `stems` is the catalog's `[compiler-stems]`, the other stems a family's names may hold.
fn matches(name: &str, compiler: &Compiler, stems: &BTreeMap<String, Vec<String>>) -> bool {
    let Some(version) = &compiler.version else {
        return false;
    };
    let name = name.to_lowercase();
    let dotless: String = version.chars().filter(char::is_ascii_digit).collect();
    std::iter::once(compiler.name)
        .chain(
            stems
                .get(compiler.name)
                .into_iter()
                .flatten()
                .map(String::as_str),
        )
        .any(|stem| name.contains(stem))
        && (name.contains(version.as_str()) || (dotless.len() > 1 && name.contains(&dotless)))
}

/// The catalog compilers for `platform`, each as `(id, name)`.
fn compilers<'a>(
    catalog: &'a Catalog,
    platform: &'a str,
) -> impl Iterator<Item = (String, &'a str)> {
    let tools = catalog
        .tools
        .iter()
        .filter(move |(_, tool)| {
            tool.kind == "compiler" && tool.tags.iter().any(|tag| tag == platform)
        })
        .map(|(id, _)| (id.clone(), id.as_str()));
    let members = catalog
        .collections
        .iter()
        .flat_map(move |(collection, family)| {
            family
                .platforms
                .get(platform)
                .into_iter()
                .flatten()
                .map(move |name| (format!("{collection}/{platform}/{name}"), name.as_str()))
        });
    tools.chain(members)
}

/// `text` as a TOML string.
fn quote(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// The project for `file`, a binary whose hash is `sha256`, on `platform`, built by one of
/// `named`.
pub(crate) fn draft(
    catalog: &Catalog,
    file: &str,
    sha256: &str,
    platform: Option<&'static str>,
    named: &[Compiler],
) -> Draft {
    let stem = Path::new(file).file_stem().map_or_else(
        || "project".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let mut candidates: Vec<String> = platform
        .into_iter()
        .flat_map(|platform| compilers(catalog, platform))
        .filter(|(_, name)| {
            named
                .iter()
                .any(|compiler| matches(name, compiler, &catalog.compiler_stems))
        })
        .map(|(id, _)| id)
        .collect();
    candidates.sort();
    candidates.dedup();
    let compiler = candidates.first().cloned();
    let artifact = Path::new(file).file_name().map_or_else(
        || file.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let toolchain = compiler.as_ref().map_or_else(
        || {
            "# No catalog compiler matched what the file names; pick one from `rbit tool list`.\n\
             # compiler = \"\"\n"
                .to_owned()
        },
        |id| format!("compiler = {}\n", quote(id)),
    );
    let target = format!(
        "[[target]]\nid = {name}\nartifact = {artifact}\nreference = {file}\nsha256 = {sha256}\n",
        name = quote(&stem),
        artifact = quote(&artifact),
        file = quote(file),
        sha256 = quote(sha256),
    );
    let toml = format!(
        "name = {name}\n\n[toolchain]\n{toolchain}\n\
         # Add one [[step]] per compiler, librarian, or linker run. See docs/project.md.\n\n\
         {target}",
        name = quote(&stem),
    );
    Draft {
        name: stem,
        platform,
        compiler,
        candidates,
        toml,
        target,
        artifact,
    }
}
