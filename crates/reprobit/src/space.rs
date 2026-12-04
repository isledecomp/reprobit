//! What reprobit keeps on disk, and which of it can go. A laptop with 128 or
//! 256 GB of storage has little room after the operating system, so every
//! byte reprobit holds is listed with whether it can be fetched or rebuilt.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use std::{env, fs};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::project::{FILE, Loaded, SCRATCH};
use crate::runner::WINE_IMAGE;
use crate::tools::{self, Receipt};
use crate::{home, ui};

/// The marker a step-cache hit refreshes, so age means time since last use.
pub(crate) const USED: &str = ".used";

/// Days an unused step-cache entry or unnamed tool stays, for `rbit gc` and the sweep.
pub(crate) const KEEP_DAYS: u64 = 14;

/// The file whose modification time records the last sweep.
const SWEPT: &str = ".swept";

const DAY: Duration = Duration::from_hours(24);

/// `days` as a duration.
pub(crate) fn days(days: u64) -> Duration {
    Duration::from_secs(days.saturating_mul(DAY.as_secs()))
}

/// What one item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Kind {
    /// Archives kept after unpacking.
    Downloads,
    /// One installed tool version.
    Tool,
    /// A container image the docker runner built.
    Image,
    /// A project's build, verify, grind, report, and log directories.
    Scratch,
    /// One entry of a project's step cache.
    Cache,
}

/// One thing on disk.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Item {
    pub(crate) kind: Kind,
    pub(crate) name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) path: Option<PathBuf>,
    pub(crate) bytes: u64,
    /// Why `rbit gc` may remove it; `None` keeps it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reclaim: Option<String>,
}

/// What a survey looks at.
pub(crate) struct Scope<'a> {
    pub(crate) project: Option<&'a Loaded>,
    /// Step-cache entries, and tools the project doesn't name, unused for longer than this are
    /// reclaimable.
    pub(crate) keep: Duration,
    /// Whether to list runner images, which asks docker or podman.
    pub(crate) images: bool,
}

/// The project in `dir`, when it has one; a directory without one is not an error,
/// because the home is surveyed either way.
pub(crate) fn project(dir: &Path) -> Result<Option<Loaded>> {
    if dir.join(FILE).is_file() {
        Loaded::open(dir).map(Some)
    } else {
        Ok(None)
    }
}

/// Removes the leftovers a writing command ends with: downloads, and tools and step-cache
/// entries that are reclaimable, at most once a day. Scratch and runner images stay, since the
/// next build reads the one and the other is shared with the user's other containers.
/// `REPROBIT_AUTO_GC=off` turns it off. A failure is a note, never the command's failure.
pub(crate) fn sweep(dir: &Path) {
    if !sweeping() {
        return;
    }
    if let Err(error) = try_sweep(dir) {
        ui::note(&format!("Sweep skipped: {error:#}"));
    }
}

/// Whether sweeps run: `REPROBIT_AUTO_GC=off` hands the tool home to something else, such as a
/// CI cache or a read-only shared install, which also stops recording tool use.
pub(crate) fn sweeping() -> bool {
    env::var_os("REPROBIT_AUTO_GC").is_none_or(|value| value != "off")
}

fn try_sweep(dir: &Path) -> Result<()> {
    let root = home::root();
    if !root.is_dir() {
        return Ok(());
    }
    let stamp = root.join(SWEPT);
    let recent = fs::metadata(&stamp)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| SystemTime::now().duration_since(at).unwrap_or_default() < DAY);
    if recent {
        return Ok(());
    }
    // Stamped first, so a concurrent command sees this sweep and skips its own.
    fs::write(&stamp, "")?;
    let loaded = project(dir)?;
    let scope = Scope {
        project: loaded.as_ref(),
        keep: days(KEEP_DAYS),
        images: false,
    };
    let leftovers: Vec<Item> = survey(&Catalog::load()?, &scope)?
        .into_iter()
        .filter(|item| matches!(item.kind, Kind::Downloads | Kind::Tool | Kind::Cache))
        .collect();
    let removed = reclaim(&leftovers, false)?;
    if !removed.is_empty() {
        let names: Vec<&str> = removed.iter().map(|item| item.name.as_str()).collect();
        ui::note(&format!(
            "Swept {} of leftovers: {}",
            human(removed.iter().map(|item| item.bytes).sum()),
            names.join(", ")
        ));
    }
    Ok(())
}

/// Lists everything reprobit holds for this user, and for `scope.project`.
pub(crate) fn survey(catalog: &Catalog, scope: &Scope<'_>) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let downloads = home::downloads();
    if downloads.exists() {
        items.push(Item {
            kind: Kind::Downloads,
            name: "downloads".into(),
            bytes: size(&downloads)?,
            path: Some(downloads),
            reclaim: Some("an install fetches and checks it again by digest".into()),
        });
    }
    let named: Vec<&String> = scope.project.map_or_default(|project| {
        let toolchain = &project.project.toolchain;
        std::iter::once(&toolchain.compiler)
            .chain(&toolchain.tools)
            .collect()
    });
    let now = SystemTime::now();
    for (root, receipt) in installs(&home::tools())? {
        // The receipt's modification time is the install's last use; see `tools::command`.
        let idle = fs::metadata(root.join(tools::RECEIPT))?
            .modified()
            .map(|used| now.duration_since(used).unwrap_or_default())?;
        let reclaim = match catalog.get(&receipt.id) {
            Err(_) => Some("no catalog lists this tool".into()),
            Ok(tool) if tools::location(&receipt.id, &tool) != root => {
                Some(format!("the catalog now pins {}", tool.version))
            }
            Ok(_) if idle > scope.keep && !named.contains(&&receipt.id) => Some(format!(
                "unused for {} days and the project here doesn't name it; `rbit setup` installs it again",
                idle.as_secs() / DAY.as_secs()
            )),
            Ok(_) => None,
        };
        items.push(Item {
            kind: Kind::Tool,
            name: format!("{} {}", receipt.id, receipt.version),
            bytes: size(&root)?,
            path: Some(root),
            reclaim,
        });
    }
    if scope.images {
        items.extend(images());
    }
    if let Some(project) = scope.project {
        items.extend(project_items(project, scope.keep)?);
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.bytes));
    Ok(items)
}

/// Removes each reclaimable item, images only when `images` is set because
/// the container store is shared with the user's other work. Returns what went.
pub(crate) fn reclaim(items: &[Item], images: bool) -> Result<Vec<Item>> {
    let mut removed = Vec::new();
    for item in items.iter().filter(|item| item.reclaim.is_some()) {
        match (&item.path, item.kind) {
            (Some(path), _) => {
                fs::remove_dir_all(path)
                    .with_context(|| format!("cannot remove {}", path.display()))?;
                if item.kind == Kind::Tool {
                    prune_empty(path.parent(), &home::tools());
                }
            }
            (None, Kind::Image) if images => {
                let Some(cli) = container_cli() else { continue };
                let status = Command::new(cli)
                    .args(["image", "rm", &item.name])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()?;
                if !status.success() {
                    continue;
                }
            }
            (None, _) => continue,
        }
        removed.push(item.clone());
    }
    Ok(removed)
}

fn project_items(project: &Loaded, keep: Duration) -> Result<Vec<Item>> {
    let state = project.state();
    let mut items = Vec::new();
    for name in SCRATCH {
        let path = state.join(name);
        if path.exists() {
            items.push(Item {
                kind: Kind::Scratch,
                name: format!("{}/{name}", project.project.state),
                bytes: size(&path)?,
                path: Some(path),
                reclaim: Some("the next build or verify writes it again".into()),
            });
        }
    }
    let cache = state.join("cache");
    if cache.is_dir() {
        let now = SystemTime::now();
        for entry in fs::read_dir(&cache)? {
            let path = entry?.path();
            if !path.is_dir() {
                continue;
            }
            let used = fs::metadata(path.join(USED))
                .or_else(|_| fs::metadata(&path))?
                .modified()?;
            let idle = now.duration_since(used).unwrap_or_default();
            items.push(Item {
                kind: Kind::Cache,
                name: format!(
                    "{}/cache/{}",
                    project.project.state,
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                bytes: size(&path)?,
                reclaim: (idle > keep).then(|| {
                    format!(
                        "unused for {} days; the step runs again",
                        idle.as_secs() / DAY.as_secs()
                    )
                }),
                path: Some(path),
            });
        }
    }
    Ok(items)
}

/// Every install under `root`: a directory holding a receipt. Ids may nest
/// (`decompme/ps2/ee-gcc2.96`), so the walk descends until it finds one.
fn installs(root: &Path) -> Result<Vec<(PathBuf, Receipt)>> {
    let mut found = Vec::new();
    if !root.is_dir() {
        return Ok(found);
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let receipt = dir.join(tools::RECEIPT);
        if receipt.is_file() {
            if let Ok(parsed) = toml::from_str::<Receipt>(&fs::read_to_string(&receipt)?) {
                found.push((dir, parsed));
            }
            continue;
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(found)
}

/// Superseded runner images are reclaimable; the current one is rebuilt only
/// at a cost of minutes, so it stays.
fn images() -> Vec<Item> {
    let Some(cli) = container_cli() else {
        return Vec::new();
    };
    let repository = WINE_IMAGE.split(':').next().unwrap_or(WINE_IMAGE);
    let Ok(output) = Command::new(&cli)
        .args([
            "image",
            "ls",
            repository,
            "--format",
            "{{.Repository}}:{{.Tag}}",
        ])
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|name| !name.is_empty() && !name.ends_with(":<none>"))
        .map(|name| Item {
            kind: Kind::Image,
            name: name.to_owned(),
            path: None,
            bytes: image_bytes(&cli, name),
            reclaim: (name != WINE_IMAGE).then(|| format!("{WINE_IMAGE} replaced it")),
        })
        .collect()
}

fn image_bytes(cli: &Path, name: &str) -> u64 {
    Command::new(cli)
        .args(["image", "inspect", name, "--format", "{{.Size}}"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
        .unwrap_or(0)
}

fn container_cli() -> Option<PathBuf> {
    tools::on_path("docker").or_else(|| tools::on_path("podman"))
}

/// Removes empty parents of a removed install up to, not including, `stop`.
fn prune_empty(mut dir: Option<&Path>, stop: &Path) {
    while let Some(path) = dir {
        if path == stop || fs::remove_dir(path).is_err() {
            break;
        }
        dir = path.parent();
    }
}

/// Bytes under `path`, symlinks counted as links, not followed.
pub(crate) fn size(path: &Path) -> Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        total += size(&entry?.path())?;
    }
    Ok(total)
}

/// `bytes` as a short human size, such as `1.9 GB`.
pub(crate) fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[expect(
        clippy::cast_precision_loss,
        reason = "a display size needs no exact bytes"
    )]
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
