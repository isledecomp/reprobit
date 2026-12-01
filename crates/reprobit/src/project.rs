//! `reprobit.toml`: one file that says what a project builds, with which
//! tool, through which steps, and what each output must equal.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::rewrite::Registers;

/// The project file name.
pub(crate) const FILE: &str = "reprobit.toml";
/// State directories that hold only what the next build or verify writes again.
pub(crate) const SCRATCH: [&str; 6] = ["stage", "verify", "grind", "reports", "logs", "behave"];
/// The lock that pins each tool's installed content.
pub(crate) const LOCK: &str = "reprobit.lock";
/// Every function a project-wide `rbit score` has seen match, one `step<TAB>symbol` per
/// line. It sits beside the lock, outside the state directory, so `rbit clean --all` keeps it
/// and every clone and worktree checks against the same record.
pub(crate) const MATCHED: &str = "reprobit.matched";

/// A whole project file.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Project {
    /// A short name for reports.
    pub(crate) name: String,
    /// Local, ignored working state: builds, caches, and reports.
    #[serde(default = "default_state")]
    pub(crate) state: String,
    /// The compiler and the tools its steps call.
    pub(crate) toolchain: Toolchain,
    /// The paths the compiler sees. Fixed spellings keep paths that a
    /// compiler writes into its output identical on every machine. Without
    /// this table, Win32 compilers under Wine see `R:\source`, `R:\build`,
    /// `R:\toolchain`, and `R:\Users\reprobit\AppData\Local\Temp`; others
    /// see `/source`, `/build`, `/toolchain`, and `/tmp`.
    #[serde(default)]
    pub(crate) paths: Option<Paths>,
    /// File extensions whose contents every compile step depends on, such as
    /// headers no step lists as an input.
    #[serde(default = "default_headers")]
    pub(crate) headers: Vec<String>,
    /// Binaries to reproduce.
    #[serde(default, rename = "target")]
    pub(crate) targets: Vec<Target>,
    /// Producer steps in run order.
    #[serde(default, rename = "step")]
    pub(crate) steps: Vec<Step>,
    /// Behaviour checks for recompiled targets, whose bytes differ by design.
    #[serde(default, rename = "check", skip_serializing_if = "Vec::is_empty")]
    pub(crate) checks: Vec<Check>,
}

/// One command run once against a target's reference and once against its
/// artifact; `rbit behave` passes when the named results agree. It certifies
/// behaviour on this input only, never byte identity.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Check {
    /// Stable id, such as `prints-usage`.
    pub(crate) id: String,
    /// The target whose two binaries run.
    pub(crate) target: String,
    /// The host command line. `${BINARY}` expands to the binary under test,
    /// copied under the reference's file name into an empty directory that is
    /// also the working directory: `["wine", "${BINARY}", "/?"]`.
    pub(crate) run: Vec<String>,
    /// A project file fed to standard input; none by default.
    #[serde(default)]
    pub(crate) stdin: Option<String>,
    /// The results that must agree: `exit`, `stdout`, `stderr`.
    #[serde(default = "default_compare")]
    pub(crate) compare: Vec<String>,
    /// Seconds each run may take before it is stopped and the check fails.
    #[serde(default = "default_timeout")]
    pub(crate) timeout: u64,
}

fn default_compare() -> Vec<String> {
    vec!["exit".into(), "stdout".into()]
}

const fn default_timeout() -> u64 {
    60
}

/// The tools a project builds with.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Toolchain {
    /// Catalog id of the compiler, such as `msvc-4.2` or `decompme/ps2/ee-gcc2.95.3-136`.
    pub(crate) compiler: String,
    /// Other catalog tools steps may call, by id.
    #[serde(default)]
    pub(crate) tools: Vec<String>,
    /// `auto`, `native`, `wine`, `wibo`, or `docker`.
    #[serde(default = "default_runner")]
    pub(crate) runner: String,
    /// Overrides where the compiler runs (`host`, `windows`, `linux-x86_64`, `linux-i386`)
    /// when the catalog's platform-wide guess is wrong for this compiler.
    #[serde(default)]
    pub(crate) runs: Option<String>,
}

/// Compiler-visible roots.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Paths {
    /// Where the project's sources appear, such as `R:\source` or `/src`.
    pub(crate) source: String,
    /// Where outputs appear.
    pub(crate) build: String,
    /// Where the compiler's own files appear.
    pub(crate) toolchain: String,
    /// The temporary directory the compiler is given.
    pub(crate) temp: String,
}

impl Project {
    /// The declared paths, or the defaults for a compiler that sees DOS
    /// paths (`dos`) or POSIX ones.
    pub(crate) fn paths(&self, dos: bool) -> Paths {
        let (source, build, toolchain, temp) = if dos {
            (
                r"R:\source",
                r"R:\build",
                r"R:\toolchain",
                r"R:\Users\reprobit\AppData\Local\Temp",
            )
        } else {
            ("/source", "/build", "/toolchain", "/tmp")
        };
        self.paths.clone().unwrap_or_else(|| Paths {
            source: source.into(),
            build: build.into(),
            toolchain: toolchain.into(),
            temp: temp.into(),
        })
    }
}

/// One binary to reproduce.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Target {
    /// Stable id, such as `program`.
    pub(crate) id: String,
    /// The rebuilt file, relative to the build root.
    pub(crate) artifact: String,
    /// The original file, relative to the project. Project-owned and never
    /// redistributed; it is read only by verification.
    pub(crate) reference: String,
    /// SHA-256 the reference must have after `normalize`, so a wrong
    /// original is caught before any comparison.
    #[serde(default)]
    pub(crate) sha256: Option<String>,
    /// Metadata normalizations applied to both sides before comparing:
    /// `pe-timestamps`, `pe-checksum`, or `build-id`. Each clears only fields
    /// a linker fills from the clock or a random source.
    #[serde(default)]
    pub(crate) normalize: Vec<String>,
    /// Values written into the built artifact after the last step, such as
    /// `{ pe-timestamp = 0x3f3a5c1e }` for the original's link time. Unlike
    /// `normalize`, the artifact itself then matches. Each value is declared
    /// here for review; nothing is read from the reference.
    #[serde(default)]
    pub(crate) stamp: BTreeMap<String, u32>,
}

/// One producer invocation.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub(crate) struct Step {
    /// Stable id, such as `compile.transform`.
    pub(crate) id: String,
    /// A command of the compiler or of a listed tool: `cl`, `objdiff-cli:objdiff-cli`,
    /// or a path inside the compiler such as `Bin/CL.EXE`.
    pub(crate) program: String,
    /// Arguments. `${SOURCE}`, `${BUILD}`, `${TOOLCHAIN}`, and `${TEMP}`
    /// expand to the compiler-visible roots.
    #[serde(default)]
    pub(crate) args: Vec<String>,
    /// Files read, as `source/…` or `build/…` (an earlier step's output).
    #[serde(default)]
    pub(crate) inputs: Vec<String>,
    /// Files written, relative to the build root.
    #[serde(default)]
    pub(crate) outputs: Vec<String>,
    /// Extra environment, with the same placeholders as `args`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) env: BTreeMap<String, String>,
    /// Declaration-only text force-included before the source: the
    /// reviewed compiler-state adjustment `rbit grind` finds.
    #[serde(default)]
    pub(crate) prelude: Option<Prelude>,
    /// Registers renamed in a function of the step's object after it
    /// compiles, by symbol: `{ _transform = { esi = "edi", edi = "esi" } }`.
    /// A rename permutes `ebx`, `esi`, and `edi` in an i386 function, which
    /// every calling convention preserves, so behaviour cannot change.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) registers: BTreeMap<String, Registers>,
    /// Add-on rewrites applied in order to the step's object after it
    /// compiles and after `registers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) rewrite: Vec<Rewrite>,
    /// The original object this step's object should equal, relative to the
    /// project, such as `reference/obj/main.obj`. Only `rbit score` and the
    /// objdiff configuration `rbit objdiff` writes read it; no step sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reference_object: Option<String>,
}

/// One add-on rewrite: `<addon> rewrite <object> <args>…`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rewrite {
    /// The add-on's catalog id, which `toolchain.tools` must list.
    pub(crate) addon: String,
    /// Arguments after the object path.
    #[serde(default)]
    pub(crate) args: Vec<String>,
}

impl Step {
    /// The `.obj` or `.o` file the step writes.
    pub(crate) fn object(&self) -> Result<&str> {
        self.outputs
            .iter()
            .find(|output| {
                Path::new(output).extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("obj") || extension == "o"
                })
            })
            .map(String::as_str)
            .with_context(|| format!("step {} writes no .obj or .o file", self.id))
    }
}

/// A declaration-only prelude. Every family emits declarations that produce
/// no code, data, or linker directives; they only steer compiler state.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, tag = "family", rename_all = "kebab-case")]
pub(crate) enum Prelude {
    /// `classes` classes sharing `functions` member declarations.
    Shape { classes: u32, functions: u32 },
    /// A grid of classes with `functions` unused inline members each.
    Pad { classes: u32, functions: u32 },
    /// `count` forward class declarations.
    Forward { count: u32 },
    /// `count` extern object declarations.
    Extern { count: u32 },
}

fn default_state() -> String {
    ".reprobit".into()
}

fn default_runner() -> String {
    "auto".into()
}

fn default_headers() -> Vec<String> {
    ["h", "hh", "hpp", "hxx", "inc", "inl"]
        .map(String::from)
        .to_vec()
}

/// A loaded project and the directory it lives in.
#[derive(Debug, Clone)]
pub(crate) struct Loaded {
    pub(crate) root: PathBuf,
    pub(crate) project: Project,
}

impl Loaded {
    /// Reads and checks `<dir>/reprobit.toml`.
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let path = dir.join(FILE);
        // A missing file stays an io error, so its JSON `kind` is `io`, but the hint ends the
        // message rather than the OS text.
        let text = fs::read_to_string(&path).map_err(|error| {
            let message = if error.kind() == std::io::ErrorKind::NotFound {
                format!(
                    "no {FILE} in {}; `rbit init` starts a project",
                    dir.display()
                )
            } else {
                format!("cannot read {}: {error}", path.display())
            };
            std::io::Error::new(error.kind(), message)
        })?;
        let project: Project =
            toml::from_str(&text).with_context(|| format!("{} is invalid", path.display()))?;
        unique("step", project.steps.iter().map(|step| step.id.as_str()))?;
        unique(
            "target",
            project.targets.iter().map(|target| target.id.as_str()),
        )?;
        unique(
            "check",
            project.checks.iter().map(|check| check.id.as_str()),
        )?;
        let mut produced: Vec<&str> = Vec::new();
        for step in &project.steps {
            for input in &step.inputs {
                if let Some(built) = input.strip_prefix("build/") {
                    ensure!(
                        produced.contains(&built),
                        "step {} reads {input}, which no earlier step writes",
                        step.id
                    );
                } else {
                    ensure!(
                        input.starts_with("source/"),
                        "step {} input {input} must start with source/ or build/",
                        step.id
                    );
                }
            }
            produced.extend(step.outputs.iter().map(String::as_str));
        }
        for target in &project.targets {
            ensure!(
                produced.contains(&target.artifact.as_str()),
                "target {} artifact {} is not a step output",
                target.id,
                target.artifact
            );
        }
        for check in &project.checks {
            ensure!(
                project
                    .targets
                    .iter()
                    .any(|target| target.id == check.target),
                "check {} names target {}, which the project does not define",
                check.id,
                check.target
            );
            ensure!(
                check.run.iter().any(|arg| arg.contains("${BINARY}")),
                "check {} never passes ${{BINARY}} to its command",
                check.id
            );
            for name in &check.compare {
                ensure!(
                    ["exit", "stdout", "stderr"].contains(&name.as_str()),
                    "check {} compares {name}; known: exit, stdout, stderr",
                    check.id
                );
            }
        }
        Ok(Self {
            root: dir.canonicalize()?,
            project,
        })
    }

    /// The local state directory.
    pub(crate) fn state(&self) -> PathBuf {
        self.root.join(&self.project.state)
    }

    /// The step with `id`.
    pub(crate) fn step(&self, id: &str) -> Result<&Step> {
        match self.project.steps.iter().find(|step| step.id == id) {
            Some(step) => Ok(step),
            None => bail!(
                "no step {id}; steps are: {}",
                self.project
                    .steps
                    .iter()
                    .map(|s| s.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    /// Rewrites one step's prelude in `reprobit.toml`, or removes it when
    /// `None`, keeping the rest of the file, comments included, as it was.
    pub(crate) fn set_prelude(&self, id: &str, prelude: Option<&Prelude>) -> Result<()> {
        self.edit_step(id, |step| {
            match prelude {
                None => {
                    step.remove("prelude");
                }
                Some(prelude) => {
                    let value: toml_edit::DocumentMut = toml::to_string(&Wrapper {
                        prelude: prelude.clone(),
                    })?
                    .parse()?;
                    let mut inline = value["prelude"]
                        .as_table()
                        .context("prelude table")?
                        .clone()
                        .into_inline_table();
                    inline.fmt();
                    step["prelude"] = toml_edit::value(inline);
                }
            }
            Ok(())
        })
    }

    /// Sets the registers renamed in one function of a step, or removes the
    /// rename when `registers` is empty.
    pub(crate) fn set_registers(
        &self,
        id: &str,
        symbol: &str,
        registers: &Registers,
    ) -> Result<()> {
        self.edit_step(id, |step| {
            let table = step
                .entry("registers")
                .or_insert_with(|| toml_edit::value(toml_edit::InlineTable::new()))
                .as_inline_table_mut()
                .context("registers must be an inline table")?;
            if registers.is_empty() {
                table.remove(symbol);
            } else {
                let mut map: toml_edit::InlineTable = registers
                    .iter()
                    .map(|(from, to)| (from.as_str(), toml_edit::Value::from(to.as_str())))
                    .collect();
                map.fmt();
                table.insert(symbol, map.into());
            }
            table.fmt();
            if table.is_empty() {
                step.remove("registers");
            }
            Ok(())
        })
    }

    /// Appends add-on rewrites to a step.
    pub(crate) fn add_rewrites(&self, id: &str, rewrites: &[Rewrite]) -> Result<()> {
        self.edit_step(id, |step| {
            let list = step
                .entry("rewrite")
                .or_insert_with(|| toml_edit::value(toml_edit::Array::new()))
                .as_array_mut()
                .context("rewrite must be an array")?;
            for rewrite in rewrites {
                let mut table = toml_edit::InlineTable::new();
                table.insert("addon", rewrite.addon.as_str().into());
                table.insert(
                    "args",
                    rewrite
                        .args
                        .iter()
                        .map(String::as_str)
                        .collect::<toml_edit::Array>()
                        .into(),
                );
                list.push(table);
            }
            list.fmt();
            Ok(())
        })
    }

    fn edit_step(
        &self,
        id: &str,
        edit: impl FnOnce(&mut toml_edit::Table) -> Result<()>,
    ) -> Result<()> {
        let path = self.root.join(FILE);
        let mut document: toml_edit::DocumentMut = fs::read_to_string(&path)?.parse()?;
        let steps = document["step"]
            .as_array_of_tables_mut()
            .context("the project has no steps")?;
        let step = steps
            .iter_mut()
            .find(|step| step["id"].as_str() == Some(id))
            .with_context(|| format!("no step {id}"))?;
        edit(step)?;
        fs::write(path, document.to_string())?;
        Ok(())
    }
}

#[derive(Serialize)]
struct Wrapper {
    prelude: Prelude,
}

impl Prelude {
    /// The declarations this prelude stands for.
    pub(crate) fn render(&self) -> String {
        match *self {
            Self::Shape { classes, functions } => shape(classes, functions),
            Self::Pad { classes, functions } => (0..classes)
                .map(|class| {
                    let members = (0..functions)
                        .map(|function| {
                            format!("\tinline void FunctionPad{class:02}x{function:02}() {{}}\n")
                        })
                        .collect::<Vec<_>>();
                    format!("class ClassPad{class:02} {{\n{}}};\n", members.concat())
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Forward { count } => (0..count)
                .map(|index| format!("class Fwd{index:03};\n"))
                .collect::<Vec<_>>()
                .concat(),
            Self::Extern { count } => (0..count)
                .map(|index| format!("extern int g_p{index:03};\n"))
                .collect::<Vec<_>>()
                .concat(),
        }
    }
}

/// Declares `functions` member functions spread over `classes` classes, in
/// the naming the original MSVC campaigns used so earlier findings carry over.
/// Fails when an id repeats, since lookups by id take the first and reports keyed by id collide.
fn unique<'a>(kind: &str, ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        ensure!(seen.insert(id), "{kind} id {id} is declared twice");
    }
    Ok(())
}

fn shape(classes: u32, functions: u32) -> String {
    let classes = classes.max(1);
    let mut counts = vec![1u32; classes as usize];
    for index in 0..functions.saturating_sub(classes) {
        counts[(index % classes) as usize] += 1;
    }
    let mut out = vec![format!(
        "// Generated declaration-only entropy shape. Emits no code or data.\n// Shape: classes={classes} functions={functions}\n\n"
    )];
    let mut number = 0u32;
    for (class, count) in counts.iter().enumerate() {
        let letter = char::from(b'A' + u8::try_from(class % 26).unwrap_or(0));
        out.push(format!("class Class{letter}aaaaa {{\npublic:\n"));
        for _ in 0..*count {
            let initial = char::from(b'A' + u8::try_from(number % 26).unwrap_or(0));
            out.push(format!(
                "\tinline void Function{initial}{}() {{}}\n",
                suffix(number / 26, 7)
            ));
            number += 1;
        }
        out.push("};\n\n".to_owned());
    }
    out.concat()
}

/// A fixed-width base-26 lowercase suffix.
fn suffix(mut value: u32, width: usize) -> String {
    let mut letters = vec![b'a'; width];
    for slot in letters.iter_mut().rev() {
        *slot = b'a' + u8::try_from(value % 26).unwrap_or(0);
        value /= 26;
    }
    String::from_utf8(letters).unwrap_or_default()
}
