//! `rbit progress`: matched and total functions per unit from the latest project-wide
//! `rbit score`, read from the snapshot that score leaves in the state directory. It builds
//! nothing, takes no lock and writes nothing.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Outcome;
use crate::project::Loaded;
use crate::score::{self, Grade, Summary};

/// The snapshot's name in the state directory.
const SNAPSHOT: &str = "score.json";

/// Matched and total functions of one unit.
#[derive(Debug, Serialize, Deserialize)]
struct Unit {
    #[serde(rename = "unit")]
    name: String,
    matched: usize,
    total: usize,
}

/// A project-wide score reduced to what `rbit progress` shows.
#[derive(Debug, Serialize, Deserialize)]
struct Snapshot {
    units: Vec<Unit>,
    matched: usize,
    total: usize,
    matched_percent: f64,
}

impl Snapshot {
    fn of(summary: &Summary) -> Self {
        let mut units: Vec<Unit> = Vec::new();
        for item in &summary.symbols {
            let name = item.unit.clone().unwrap_or_default();
            let at = units
                .iter()
                .position(|unit| unit.name == name)
                .unwrap_or_else(|| {
                    units.push(Unit {
                        name,
                        matched: 0,
                        total: 0,
                    });
                    units.len() - 1
                });
            units[at].total += 1;
            units[at].matched += usize::from(matches!(item.grade, Grade::Exact | Grade::Reloc));
        }
        Self {
            units,
            matched: summary.exact + summary.reloc,
            total: summary.functions,
            matched_percent: summary.matched_percent,
        }
    }
}

fn path(state: &Path) -> PathBuf {
    state.join(SNAPSHOT)
}

/// Records `summary` as the project's latest score, replacing the file whole so a reader
/// never sees half of it.
pub(super) fn record(state: &Path, summary: &Summary) -> Result<()> {
    fs::create_dir_all(state).with_context(|| format!("cannot create {}", state.display()))?;
    let target = path(state);
    let partial = target.with_extension("json.part");
    fs::write(&partial, serde_json::to_vec_pretty(&Snapshot::of(summary))?)
        .with_context(|| format!("cannot write {}", partial.display()))?;
    fs::rename(&partial, &target).with_context(|| format!("cannot write {}", target.display()))
}

/// Shows the latest recorded score of the project in `dir`.
pub(super) fn progress(dir: &Path) -> Result<Outcome> {
    let loaded = Loaded::open(dir)?;
    let file = path(&loaded.state());
    let Ok(bytes) = fs::read(&file) else {
        let message = "no score recorded yet; run `rbit score`";
        return Ok(Outcome {
            ok: true,
            json: json!({ "recorded": false, "message": message }),
            text: format!("{message}\n"),
        });
    };
    let snapshot: Snapshot = serde_json::from_slice(&bytes)
        .with_context(|| format!("cannot read {}; run `rbit score` again", file.display()))?;
    let mut text = String::new();
    for unit in &snapshot.units {
        writeln!(
            text,
            "{:>5}/{:<5} {:>6.2}%  {}",
            unit.matched,
            unit.total,
            score::percent(unit.matched, unit.total),
            unit.name
        )?;
    }
    writeln!(
        text,
        "{}/{} functions matched ({:.2}%)",
        snapshot.matched, snapshot.total, snapshot.matched_percent
    )?;
    let mut json = serde_json::to_value(&snapshot)?;
    json["recorded"] = true.into();
    Ok(Outcome {
        ok: true,
        json,
        text,
    })
}
