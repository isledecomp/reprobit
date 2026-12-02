//! `rbit triage`: the functions worth a worker's time next, cheapest first, each with why
//! and the attempts it has left.

use std::fmt::Write as _;

use anyhow::Result;
use serde::Serialize;
use serde_json::json;

use super::Outcome;
use super::score::graded;
use crate::project::Loaded;
use crate::score::{self, Grade, Scored, Twin};
use crate::work;

/// Why a function is worth an attempt, cheapest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum Reason {
    /// A matched function shares its reference shape, so its source can be copied.
    Twin,
    /// Within a tenth of its reference.
    Near,
    Different,
    Missing,
}

/// The attempts a function has used and has left.
#[derive(Debug, Serialize)]
struct Budget {
    attempts: usize,
    limit: usize,
    left: usize,
}

/// One function to hand to a worker.
#[derive(Debug, Serialize)]
struct Entry {
    unit: Option<String>,
    name: String,
    reason: Reason,
    grade: Grade,
    #[serde(skip_serializing_if = "Option::is_none")]
    distance: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_distance: Option<u64>,
    matching_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    twin: Option<Twin>,
    budget: Budget,
}

fn reason(item: &Scored) -> Reason {
    if item.twin.is_some() {
        Reason::Twin
    } else if item.near() {
        Reason::Near
    } else if item.grade == Grade::Missing {
        Reason::Missing
    } else {
        Reason::Different
    }
}

pub(super) fn triage(loaded: &Loaded, limit: usize) -> Result<Outcome> {
    let summary = score::total(graded(loaded, &[])?);
    let spent = work::attempts(&loaded.state())?;
    let mut stopped = 0;
    let mut entries = Vec::new();
    for item in summary.symbols {
        if matches!(item.grade, Grade::Exact | Grade::Reloc) {
            continue;
        }
        let unit = item.unit.clone().unwrap_or_default();
        let attempts = spent
            .get(&(unit, item.name.clone()))
            .copied()
            .unwrap_or_default();
        let left = work::ATTEMPTS.saturating_sub(attempts);
        if left == 0 {
            stopped += 1;
            continue;
        }
        entries.push(Entry {
            reason: reason(&item),
            unit: item.unit,
            name: item.name,
            grade: item.grade,
            distance: item.distance,
            max_distance: item.max_distance,
            matching_percent: item.matching_percent,
            twin: item.twin,
            budget: Budget {
                attempts,
                limit: work::ATTEMPTS,
                left,
            },
        });
    }
    // Stable, so equal keys keep the project's unit and symbol order.
    entries.sort_by_key(|entry| (entry.reason, entry.distance.unwrap_or(u64::MAX)));
    let total = entries.len();
    entries.truncate(limit);
    let mut text = String::new();
    for entry in &entries {
        let unit = entry.unit.as_deref().unwrap_or_default();
        let twin = entry
            .twin
            .as_ref()
            .map_or_else(String::new, |twin| format!(", copy {}", twin.name));
        writeln!(
            text,
            "{:<9}  {unit}: {} ({} attempts left{twin})",
            format!("{:?}", entry.reason).to_lowercase(),
            entry.name,
            entry.budget.left
        )?;
    }
    writeln!(
        text,
        "{} of {total} listed; {stopped} stopped at their budget",
        entries.len()
    )?;
    Ok(Outcome {
        ok: true,
        json: json!({ "functions": entries, "total": total, "stopped": stopped }),
        text,
    })
}
