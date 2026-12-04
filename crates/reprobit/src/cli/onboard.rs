//! `rbit onboard`: a binary becomes a project skeleton.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use std::time::Duration;

use serde_json::{Value, json};

use super::Outcome;
use super::project::ignore_state;
use crate::catalog::Catalog;
use crate::onboard;
use crate::project::FILE;
use crate::runner::child;
use crate::scan::Draft;
use crate::template::Template;
use crate::tools;

/// What `rbit onboard` takes.
#[derive(Debug, clap::Args)]
pub(crate) struct OnboardArgs {
    /// The binary.
    binary: PathBuf,
    /// Project directory to create; it must hold no reprobit.toml yet.
    #[arg(long, default_value = ".")]
    dir: PathBuf,
    /// Start from this catalog template (a tool of kind `template`, see `rbit tool list
    /// --kind template`) instead of the scan's drafted compiler: its reprobit.toml skeleton
    /// and notes are copied into the project.
    #[arg(long)]
    template: Option<String>,
    /// Then run the splitter from the catalog in the project directory.
    #[arg(long)]
    split: bool,
    /// Seconds the split may run before it is stopped.
    #[arg(long, default_value_t = 600)]
    timeout: u64,
}

/// Makes `dir` a project for `binary`, from catalog template `template` if given, then,
/// given a timeout in seconds, splits it.
pub(super) fn onboard(args: &OnboardArgs) -> Result<Outcome> {
    let OnboardArgs {
        binary,
        dir,
        template,
        split,
        timeout,
    } = args;
    let (binary, dir, template) = (binary.as_path(), dir.as_path(), template.as_deref());
    let split = split.then_some(*timeout);
    let manifest = dir.join(FILE);
    if manifest.exists() {
        bail!("{} already exists", manifest.display());
    }
    let bytes = fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    let file = binary
        .file_name()
        .with_context(|| format!("{} names no file", binary.display()))?
        .to_string_lossy()
        .into_owned();
    let recon = crate::scan::identify(&bytes);
    let reference = format!("reference/{file}");
    let catalog = Catalog::load()?;
    let kit = template
        .map(|id| Template::load(&catalog, id))
        .transpose()?;
    let draft = crate::scan::draft(
        &catalog,
        &reference,
        &crate::digest::bytes(&bytes),
        recon.format.as_ref().and_then(|format| format.platform),
        &recon.compilers,
    );

    let mut created: Vec<PathBuf> = Vec::new();
    let mut write = |relative: &str, contents: &[u8]| -> Result<()> {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, contents).with_context(|| format!("cannot write {}", path.display()))?;
        created.push(path);
        Ok(())
    };
    write(&reference, &bytes)?;
    if let Some(kit) = &kit {
        write(FILE, draft.toml_from(&kit.skeleton).as_bytes())?;
        for (name, contents) in &kit.files {
            write(name, contents)?;
        }
    } else {
        write(FILE, draft.toml.as_bytes())?;
    }
    write(
        "symbol_addrs.txt",
        onboard::symbol_addrs(&recon.symbols)?.as_bytes(),
    )?;
    write(
        "include/ctx.h",
        onboard::context(&file, &recon.symbols)?.as_bytes(),
    )?;
    let settings = kit.as_ref().map(|kit| &kit.settings);
    let splitter = settings
        .and_then(|settings| settings.splitter.as_deref())
        .or_else(|| {
            recon
                .format
                .as_ref()
                .and_then(|format| onboard::splitter(&catalog, format))
        });
    let splat_compiler = settings
        .and_then(|settings| settings.splat_compiler.as_deref())
        .or_else(|| {
            draft
                .compiler
                .as_deref()
                .and_then(|compiler| onboard::splat_compiler(&catalog, compiler))
        });
    match (splitter, &recon.format) {
        (Some("splat"), Some(format)) => write(
            "splat.yaml",
            onboard::splat(&draft.name, &reference, bytes.len(), format, splat_compiler)?
                .as_bytes(),
        )?,
        (Some("dtk"), _) => write("config.yml", onboard::dtk(&reference).as_bytes())?,
        _ => {}
    }
    ignore_state(dir)?;
    report(dir, &created, &draft, template, splitter, split)
}

/// The outcome of an onboard: what was created, what to do next, and, given a timeout in
/// seconds, the split run.
fn report(
    dir: &Path,
    created: &[PathBuf],
    draft: &Draft,
    template: Option<&str>,
    splitter: Option<&str>,
    split: Option<u64>,
) -> Result<Outcome> {
    let mut next = Vec::new();
    if template.is_none() && draft.compiler.is_none() {
        next.push(format!(
            "pick a compiler in {FILE}; no catalog compiler matched what the file names"
        ));
    }
    match splitter {
        Some("splat") => next.push("split with `rbit tool run splat split splat.yaml`".into()),
        Some("dtk") => {
            next.push("split with `rbit tool run dtk dol split config.yml split`".into());
        }
        _ => {}
    }
    next.push(if template.is_some() {
        "adapt the template's [[step]] to each source in reprobit.toml, then `rbit setup`".into()
    } else {
        "add a [[step]] per compiler or linker run, then `rbit setup`".into()
    });
    let mut text = String::new();
    for path in created {
        writeln!(text, "Created {}", path.display())?;
    }
    write!(text, "Next: {}", next.join("; "))?;
    let mut json = json!({
        "created": created,
        "name": draft.name,
        "candidates": draft.candidates,
        "next": next,
    });
    if let Some(template) = template {
        json["template"] = json!(template);
    } else if let Some(compiler) = &draft.compiler {
        json["compiler"] = json!(compiler);
    }
    if let Some(splitter) = splitter {
        json["splitter"] = json!(splitter);
    }
    let mut ok = true;
    if let (Some(timeout), Some(tool)) = (split, splitter) {
        let ran = run_split(tool, dir, timeout)?;
        ok = ran["status"] == 0 && ran["timed_out"] == false;
        write!(
            text,
            "\nSplit with {tool}: {}",
            if ok { "done" } else { "failed" }
        )?;
        json["split"] = ran;
    }
    Ok(Outcome { ok, json, text })
}

/// Runs `tool`'s split in `dir`, stopped after `timeout` seconds: its arguments, exit status
/// and whether it ran out of time.
fn run_split(tool: &str, dir: &Path, timeout: u64) -> Result<Value> {
    let args: &[&str] = if tool == "dtk" {
        &["dol", "split", "config.yml", "split"]
    } else {
        &["split", "splat.yaml"]
    };
    let installed = tools::install(&Catalog::load()?, tool)?;
    let mut command = tools::launch(&tools::command(&installed, None)?);
    command.args(args).current_dir(dir);
    let output = child::run(command, None, Duration::from_secs(timeout))
        .with_context(|| format!("cannot start {tool}"))?;
    Ok(json!({
        "tool": tool,
        "args": args,
        "status": output.as_ref().and_then(|output| output.status.code()),
        "timed_out": output.is_none(),
        "log": output.map(|output| format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )),
    }))
}
