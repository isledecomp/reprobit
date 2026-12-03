//! Accepting a change to a compile step. A prelude or a flag recompiles every
//! function in the step's unit, so a change is saved only when each function that
//! matched its reference before still matches after it.

use std::collections::BTreeSet;
use std::fs;

use anyhow::Result;

use crate::addon::{Judge, Reference};
use crate::build;
use crate::catalog::Catalog;
use crate::project::{Loaded, Step};
use crate::score;

/// The functions of `reference` that the step as saved matches and `changed`, the
/// same step with the change made, does not.
pub(crate) fn regressions(
    loaded: &Loaded,
    changed: &Step,
    reference: &[u8],
) -> Result<Vec<String>> {
    let current = loaded.step(&changed.id)?;
    let catalog = Catalog::load()?;
    let compiler = build::compiler(loaded, &catalog)?;
    let (stage, headers) = build::stage(loaded, &compiler, &loaded.state().join("accept"))?;
    // A verdict hook demotes a function the engine matched, and a demoted one is not kept.
    let judge = Judge::open(loaded)?;
    let matched = |step: &Step| -> Result<BTreeSet<String>> {
        build::run_step(loaded, &catalog, &compiler, &stage, step, &headers, true)?;
        let built = fs::read(stage.build().join(step.object()?))?;
        let mut graded = score::score(reference, &built, &[], step.isa())?.symbols;
        judge.demote(&mut graded, &built, &Reference::Object(reference))?;
        Ok(graded
            .into_iter()
            .filter(score::Scored::matched)
            .map(|scored| scored.name)
            .collect())
    };
    let lost = matched(current).and_then(|before| {
        let after = matched(changed)?;
        Ok(before.difference(&after).cloned().collect())
    });
    stage.finish();
    lost
}
