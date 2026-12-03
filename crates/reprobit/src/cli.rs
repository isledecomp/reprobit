//! Commands. Each returns one JSON value (for `--json` and the MCP server)
//! and a short human summary, so both audiences read the same facts.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use serde_json::Value;

use crate::catalog::Catalog;
use crate::project::{Loaded, Project};

mod behave;
mod demangle;
mod locate;
mod objdiff;
mod onboard;
mod progress;
mod project;
mod scan;
mod score;
mod space;
mod status;
mod tidy;
mod tool;
mod work;
pub(crate) use tool::ToolCommand;

/// Rebuild old software byte for byte with its original compiler, and show
/// why the result can be trusted.
#[derive(Debug, Parser)]
#[command(
    name = "rbit",
    version,
    about,
    after_help = "Start with `rbit status` in a project, or `rbit tool list` to browse the catalog."
)]
pub(crate) struct Cli {
    /// Print machine-readable JSON on stdout.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    /// Print only results and errors, not progress.
    #[arg(short, long, global = true)]
    pub(crate) quiet: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// Every command.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Start a project: write reprobit.toml and ignore the local state.
    Init {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Catalog id of the compiler, such as msvc-4.2 or decompme/ps2/ee-gcc2.95.3-136.
        #[arg(long)]
        compiler: String,
        /// Project name; defaults to the directory name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Install the project's compiler and tools, then pin them in reprobit.lock.
    Setup {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Show matched and total functions per unit from the latest `rbit score`; builds nothing.
    Progress {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Show what is ready and the next thing to do.
    Status {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Incremental developer build; reuses unchanged steps.
    Build {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// An object the build must write, as objdiff passes it; the build fails when
        /// no step writes it. Every changed step still rebuilds.
        #[arg(long)]
        object: Option<PathBuf>,
    },
    /// Build from scratch, compare every target with its reference, and write the trust report.
    Verify {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Show where the last build differs from the references, without rebuilding.
    Diff {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Search declaration-only preludes until one function matches a reference object.
    Grind {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// The compile step to adjust.
        #[arg(long)]
        step: String,
        /// The function's symbol, such as _transform.
        #[arg(long)]
        symbol: String,
        /// The reference object holding the original function; default the step's
        /// reference-object.
        #[arg(long)]
        reference_object: Option<PathBuf>,
        /// Families to try: shape, pad, forward, extern, registers, or an add-on id. Default: all.
        #[arg(long = "family")]
        families: Vec<String>,
        #[command(flatten)]
        limits: LimitArgs,
        #[command(flatten)]
        addon: AddonLimitArgs,
        /// Save the match into reprobit.toml.
        #[arg(long)]
        accept: bool,
    },
    /// Sweep a compile step's flags one change at a time until one function matches its
    /// reference object. Reports the change; saves nothing.
    Flags(project::FlagArgs),
    /// Run decomp-permuter on one function that is a near miss of its reference, within
    /// limits. Reports an output source only when it rebuilds to the reference bytes.
    Permute(project::PermuteArgs),
    /// Compile a step with a candidate in place of its C source; `compile.sh` for the permuter.
    #[command(hide = true)]
    PermuteCompile(project::PermuteCompileArgs),
    /// Grade each function of a built object against its reference object: exact, reloc
    /// (only relocation targets differ), different, or missing. With no objects, grade
    /// every step that names a reference-object.
    Score {
        /// The object holding the original functions, then the object the build wrote.
        #[arg(num_args = 0..=2, value_names = ["REFERENCE", "BUILT"])]
        objects: Vec<PathBuf>,
        /// Project directory, when no objects are given.
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Functions to grade; default every function the reference defines.
        #[arg(long = "symbol")]
        symbols: Vec<String>,
        /// Fail only when a function recorded in reprobit.matched stopped matching.
        #[arg(long)]
        regressions: bool,
        /// Drop graded functions that no longer match from reprobit.matched.
        #[arg(long)]
        forget: bool,
    },
    /// Run each `[[check]]`: one command against a target's reference and its artifact, whose
    /// exit code and output must agree. For recompiled targets, whose bytes differ by design.
    Behave {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Checks to run; default all.
        #[arg(long = "check")]
        checks: Vec<String>,
    },
    /// List the project's mangled `extern "C"` declarations with the class and method each
    /// stands for, and with --accept rewrite their calls into C++ where every function's
    /// verdict stays the same.
    Tidy {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Rewrite the calls, and remove the declarations nothing uses.
        #[arg(long)]
        accept: bool,
    },
    /// Write objdiff.json for objdiff and `objdiff-cli report`, from each step's
    /// reference-object.
    Objdiff {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Find where each function of a library's objects sits in a linked binary, relocated
    /// fields aside, so library code counts apart from decompiled code
    Locate {
        /// The linked binary to search.
        binary: PathBuf,
        /// `ar` archives (`.a`, `.lib`) or objects whose functions to find.
        #[arg(required = true)]
        libraries: Vec<PathBuf>,
        /// Also list members with no function placed.
        #[arg(long)]
        all: bool,
    },
    /// List a binary's crypto constants, imports tagged by purpose, debug records, source file
    /// names, and strings, from its bytes alone; no disassembler.
    Scan {
        /// The binary to read.
        binary: PathBuf,
        /// Fewest printable characters a string needs.
        #[arg(long, default_value_t = 4)]
        min: usize,
        /// Most strings to list, first by offset; `strings_total` counts them all.
        #[arg(long, default_value_t = 200)]
        limit: usize,
        /// Add `draft`: a `reprobit.toml` with the catalog compiler that matches what the file
        /// names, and the file as the target's reference.
        #[arg(long)]
        draft: bool,
    },
    /// Turn a binary into a project skeleton: the scan's drafted reprobit.toml, the binary as
    /// its reference, a splat symbol map, an m2ctx-style context, and the splat or dtk config
    /// its platform needs.
    Onboard {
        /// The binary.
        binary: PathBuf,
        /// Project directory to create; it must hold no reprobit.toml yet.
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Then run the splitter from the catalog in the project directory.
        #[arg(long)]
        split: bool,
        /// Seconds the split may run before it is stopped.
        #[arg(long, default_value_t = 600)]
        timeout: u64,
    },
    /// List the functions worth a worker's time next: twins of matched functions, then near
    /// misses, then the rest, each with the attempts it has left. Writes nothing.
    Triage {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Most functions to list; `total` counts them all.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Claim the next function triage lists, or the one named, and print its context: source,
    /// reference assembly, data, callers, twin, and earlier attempts. Claims never collide.
    Claim(work::ClaimArgs),
    /// Compile a source for a claimed function in a stage of the claim's own and print the
    /// verdict: exact, reloc, near, different, missing, error, repeat, or stop.
    Submit {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// The id `rbit claim` returned.
        #[arg(long)]
        claim: String,
        /// The unit's whole source file, as the worker rewrote it.
        #[arg(long)]
        source: PathBuf,
    },
    /// After a source edit, drop each saved prelude the build no longer needs.
    Repair {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Print compile steps from a `compile_commands.json`, as `CMake`, Ninja, Meson, and Bear
    /// write it, as TOML to append to reprobit.toml.
    Import {
        /// The compilation database.
        database: PathBuf,
        /// Project directory; sources must live under it.
        #[arg(long, default_value = ".")]
        dir: PathBuf,
    },
    /// Remove local build state; `--all` also drops the step cache and Wine prefix.
    Clean {
        /// Project directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Remove everything under the state directory.
        #[arg(long)]
        all: bool,
    },
    /// Read each symbol's class, method, parameter types and flags: `CodeWarrior`, then MSVC,
    /// then Itanium. A name no scheme reads is reported as not mangled.
    Demangle {
        /// Linker symbols, such as `what__Q23std9exceptionCFv`.
        #[arg(required = true)]
        symbols: Vec<String>,
    },
    /// Browse, install, run, and remove catalog tools.
    #[command(subcommand)]
    Tool(ToolCommand),
    /// List catalog compilers; the same as `rbit tool list --kind compiler`.
    Compilers {
        /// Text to look for in ids, summaries, and tags.
        filter: Option<String>,
        /// Only installed compilers.
        #[arg(long)]
        installed: bool,
    },
    /// Show what reprobit keeps on disk and how much `rbit gc` would free.
    Space {
        /// Project directory; its state is included when it holds a reprobit.toml.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Step-cache entries, and tools the project doesn't name, unused for more days than this
        /// count as reclaimable.
        #[arg(long, default_value_t = crate::space::KEEP_DAYS)]
        keep_days: u64,
    },
    /// Free disk space: downloads, tool versions the catalog dropped, idle tools the project
    /// doesn't name, project scratch, and idle step-cache entries.
    Gc {
        /// Project directory; its state is included when it holds a reprobit.toml.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Keep step-cache entries, and tools the project doesn't name, used within this many days.
        #[arg(long, default_value_t = crate::space::KEEP_DAYS)]
        keep_days: u64,
        /// Also remove superseded runner images from docker or podman.
        #[arg(long)]
        images: bool,
        /// List what would go and remove nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the JSON Schema for `project` (reprobit.toml) or `catalog`.
    Schema {
        /// project or catalog.
        name: String,
    },
    /// Serve these commands to AI agents over MCP on stdin and stdout.
    #[cfg(feature = "mcp")]
    Mcp {
        /// Serve only these tools, such as `status,diff,verify`; each listed schema costs
        /// every agent context. Default: every tool.
        #[arg(long, value_delimiter = ',')]
        tools: Vec<String>,
    },
}

/// The limits of a search loop, such as grind or the flag sweep.
#[derive(Debug, Clone, Copy, clap::Args)]
pub(crate) struct LimitArgs {
    /// Most compiles past the step as it is.
    #[arg(long, default_value_t = 64)]
    limit: usize,
    /// Most compiles in a row that do not lower the best instruction distance.
    #[arg(long, default_value_t = 32)]
    stall: usize,
    /// Most seconds to search.
    #[arg(long, default_value_t = 600)]
    timeout: u64,
}

impl From<LimitArgs> for crate::limits::Limits {
    /// The step as it is compiles once before the `limit` changes.
    fn from(args: LimitArgs) -> Self {
        Self {
            attempts: args.limit.saturating_add(1),
            stall: args.stall,
            timeout: args.timeout,
        }
    }
}

/// What one call of an add-on's script may spend, past the defaults.
#[derive(Debug, Clone, Copy, clap::Args)]
pub(crate) struct AddonLimitArgs {
    /// Most Lua instructions one add-on call runs. Default: 200000000.
    #[arg(long = "addon-budget", id = "addon_budget")]
    budget: Option<u64>,
    /// Most MiB of memory one add-on call holds. Default: 256.
    #[arg(long = "addon-memory", id = "addon_memory")]
    memory: Option<usize>,
    /// Most seconds one add-on call runs. Default: 30.
    #[arg(long = "addon-timeout", id = "addon_timeout")]
    timeout: Option<u64>,
}

impl From<AddonLimitArgs> for crate::script::Limits {
    fn from(args: AddonLimitArgs) -> Self {
        let default = Self::default();
        Self {
            instructions: args.budget.unwrap_or(default.instructions),
            memory: args
                .memory
                .map_or(default.memory, |mib| mib.saturating_mul(1 << 20)),
            timeout: args
                .timeout
                .map_or(default.timeout, std::time::Duration::from_secs),
        }
    }
}

/// A command's result.
#[derive(Debug)]
pub(crate) struct Outcome {
    pub(crate) ok: bool,
    pub(crate) json: Value,
    pub(crate) text: String,
}

/// ` (name)` after a raw symbol, for the demangled name of a mangled one; empty when there is none.
fn shown(demangled: Option<&str>) -> String {
    demangled.map_or_else(String::new, |name| format!(" ({name})"))
}

fn done(json: Value, text: String) -> Outcome {
    Outcome {
        ok: true,
        json,
        text,
    }
}

impl Command {
    /// Reads `rbit score <dir>` as `rbit score --dir <dir>`, since every other project
    /// command takes its directory as the positional argument.
    fn normalized(self) -> Self {
        match self {
            Self::Score {
                mut objects,
                symbols,
                regressions,
                forget,
                ..
            } if objects.len() == 1 && objects[0].is_dir() => Self::Score {
                dir: objects.remove(0),
                objects,
                symbols,
                regressions,
                forget,
            },
            other => other,
        }
    }

    /// The project directory of a command that writes and so ends with a sweep of leftovers;
    /// `None` for a command that only reads or already removes things.
    fn sweeps(&self) -> Option<PathBuf> {
        match self {
            Self::Setup { dir }
            | Self::Build { dir, .. }
            | Self::Verify { dir }
            | Self::Grind { dir, .. }
            | Self::Score { dir, .. }
            | Self::Behave { dir, .. }
            | Self::Objdiff { dir }
            | Self::Tidy { dir, .. }
            | Self::Import { dir, .. } => Some(dir.clone()),
            Self::Flags(args) => Some(args.dir.clone()),
            Self::Permute(args) => Some(args.dir.clone()),
            Self::Tool(ToolCommand::Install { .. } | ToolCommand::Run { .. }) => {
                Some(PathBuf::from("."))
            }
            _ => None,
        }
    }
}

/// Runs one command, then sweeps leftovers when it wrote.
pub(crate) fn run(command: Command) -> Result<Outcome> {
    let command = command.normalized();
    let sweeps = command.sweeps();
    let outcome = dispatch(command)?;
    if let Some(dir) = sweeps {
        crate::space::sweep(&dir);
    }
    Ok(outcome)
}

/// The JSON schema of `project` or `catalog`.
fn schema(name: &str) -> Result<Outcome> {
    let schema = match name {
        "project" => schemars::schema_for!(Project),
        "catalog" => schemars::schema_for!(Catalog),
        other => bail!("no schema {other}; use project or catalog"),
    };
    let text = serde_json::to_string_pretty(&schema)?;
    Ok(done(serde_json::to_value(&schema)?, text))
}

fn dispatch(command: Command) -> Result<Outcome> {
    match command {
        Command::Init {
            dir,
            compiler,
            name,
        } => project::init(&dir, &compiler, name),
        Command::Setup { dir } => project::setup(&Loaded::open(&dir)?),
        Command::Status { dir } => status::status(&dir),
        Command::Progress { dir } => progress::progress(&dir),
        Command::Build { dir, object } => project::build(&Loaded::open(&dir)?, object.as_deref()),
        Command::Verify { dir } => project::verify(&Loaded::open(&dir)?),
        Command::Diff { dir } => project::diff(&Loaded::open(&dir)?),
        Command::Grind {
            dir,
            step,
            symbol,
            reference_object,
            families,
            limits,
            addon,
            accept,
        } => {
            let search = project::Search {
                step,
                symbol,
                reference_object,
                families,
                limits: limits.into(),
                addon: addon.into(),
                accept,
            };
            project::grind(&dir, &search)
        }
        Command::Flags(args) => project::flags(&args),
        Command::Permute(args) => project::permute(&args),
        Command::PermuteCompile(args) => project::permute_compile(&args),
        Command::Score {
            objects,
            dir,
            symbols,
            regressions,
            forget,
        } => score::score(&score::Request {
            objects,
            dir,
            symbols,
            regressions,
            forget,
        }),
        Command::Behave { dir, checks } => behave::behave(&Loaded::open(&dir)?, &checks),
        Command::Tidy { dir, accept } => tidy::tidy(&dir, accept),
        Command::Objdiff { dir } => objdiff::objdiff(&Loaded::open(&dir)?),
        Command::Locate {
            binary,
            libraries,
            all,
        } => locate::locate(&binary, &libraries, all),
        Command::Scan {
            binary,
            min,
            limit,
            draft,
        } => scan::scan(&binary, min, limit, draft),
        Command::Onboard {
            binary,
            dir,
            split,
            timeout,
        } => onboard::onboard(&binary, &dir, split.then_some(timeout)),
        Command::Triage { dir, limit } => work::triage(&Loaded::open(&dir)?, limit),
        Command::Claim(args) => work::claim(&args),
        Command::Submit { dir, claim, source } => {
            work::submit(&Loaded::open(&dir)?, &claim, &source)
        }
        Command::Repair { dir } => project::repair(&Loaded::open(&dir)?),
        Command::Import { database, dir } => project::import(&database, &dir),
        Command::Clean { dir, all } => project::clean(&Loaded::open(&dir)?, all),
        Command::Demangle { symbols } => demangle::demangle(&symbols),
        Command::Tool(command) => tool::run(command),
        Command::Compilers { filter, installed } => tool::compilers(filter, installed),
        Command::Space { dir, keep_days } => space::space(&dir, keep_days),
        Command::Gc {
            dir,
            keep_days,
            images,
            dry_run,
        } => space::gc(&dir, keep_days, images, dry_run),
        Command::Schema { name } => schema(&name),
        #[cfg(feature = "mcp")]
        Command::Mcp { .. } => {
            bail!("`rbit mcp` serves on stdin; it cannot run as a nested command")
        }
    }
}
