//! A `reprobit.toml` proposed from a scan: the catalog compilers for the file's platform that
//! match a compiler the file names, and one target whose reference is the file itself.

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
}

impl Draft {
    /// The `reprobit.toml` text with `skeleton`, a template's, in place of the drafted
    /// toolchain.
    pub(crate) fn toml_from(&self, skeleton: &str) -> String {
        format!(
            "name = {}\n\n{skeleton}\n{}",
            quote(&self.name),
            self.target
        )
    }
}

/// Other stems a catalog compiler name may hold for `family`, beside the family itself.
fn aliases(family: &str) -> &'static [&'static str] {
    match family {
        "gcc" => &["egcs"],
        "mwcc" => &["mwcps2"],
        "watcom" => &["wcc"],
        "borland" => &["bcc"],
        "msvc" => &["msc"],
        _ => &[],
    }
}

/// `name` is a build of `compiler`: it holds a stem of its family and its version, with or
/// without the dots, as the catalog spells versions both ways (`gcc2.95.2`, `mwcc_233_144`).
fn matches(name: &str, compiler: &Compiler) -> bool {
    let Some(version) = &compiler.version else {
        return false;
    };
    let name = name.to_lowercase();
    let dotless: String = version.chars().filter(char::is_ascii_digit).collect();
    std::iter::once(compiler.name)
        .chain(aliases(compiler.name).iter().copied())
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
        .filter(|(_, name)| named.iter().any(|compiler| matches(name, compiler)))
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
    }
}
