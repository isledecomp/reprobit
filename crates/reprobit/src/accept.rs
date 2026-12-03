//! Accepting a change to a compile step. A prelude or a flag recompiles every
//! function in the step's unit, so a change is saved only when each function that
//! matched its reference before still matches after it.

use std::collections::BTreeSet;
use std::fs;

use anyhow::Result;

use crate::build;
use crate::catalog::Catalog;
use crate::project::{Loaded, Step};
use crate::score::{self, Grade};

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
    let matched = |step: &Step| -> Result<BTreeSet<String>> {
        build::run_step(loaded, &catalog, &compiler, &stage, step, &headers, true)?;
        let built = fs::read(stage.build().join(step.object()?))?;
        Ok(score::score(reference, &built, &[], step.isa())?
            .symbols
            .into_iter()
            .filter(|scored| matches!(scored.grade, Grade::Exact | Grade::Reloc))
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
