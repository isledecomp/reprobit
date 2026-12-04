//! The limits every agent loop stops on: an attempt budget, a stall, and a
//! timeout. A loop feeds each attempt's distance to a [`Meter`], which names
//! the [`Stop`] once a limit is reached, so a lead reads why a loop ended and
//! raises that one limit.

use std::time::{Duration, Instant};

use serde::Serialize;

/// Why a loop ended without a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Stop {
    /// It used its attempt budget.
    Budget,
    /// Attempts in a row failed to lower the best distance.
    Stall,
    /// It ran past its timeout.
    Timeout,
    /// An add-on script outgrew its memory limit.
    Memory,
    /// An add-on script used its instruction budget.
    AddonBudget,
    /// An add-on script ran past its timeout.
    AddonTimeout,
    /// It ran out of things to try before any limit.
    Exhausted,
    /// The function was too far from its reference to start; `rbit permute` only.
    Gate,
}

/// A loop's limits.
#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct Limits {
    /// Most attempts.
    pub(crate) attempts: usize,
    /// Most attempts in a row that do not lower the best distance.
    pub(crate) stall: usize,
    /// Most seconds.
    pub(crate) timeout: u64,
}

/// Counts a loop's attempts against its [`Limits`].
#[derive(Debug)]
pub(crate) struct Meter {
    limits: Limits,
    started: Instant,
    used: usize,
    best: Option<u64>,
    since: usize,
}

impl Meter {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            limits,
            started: Instant::now(),
            used: 0,
            best: None,
            since: 0,
        }
    }

    /// Records one attempt at `distance`, `None` when it has none, such as a build
    /// that lacks the function, and names the limit it reached.
    pub(crate) fn record(&mut self, distance: Option<u64>) -> Option<Stop> {
        self.used += 1;
        match (distance, self.best) {
            (Some(distance), best) if best.is_none_or(|best| distance < best) => {
                self.best = Some(distance);
                self.since = 0;
            }
            _ => self.since += 1,
        }
        self.limit()
    }

    /// The limit already reached, if any; the timeout counts while no attempt arrives.
    pub(crate) fn limit(&self) -> Option<Stop> {
        if self.started.elapsed() >= Duration::from_secs(self.limits.timeout) {
            Some(Stop::Timeout)
        } else if self.used >= self.limits.attempts {
            Some(Stop::Budget)
        } else if self.since >= self.limits.stall {
            Some(Stop::Stall)
        } else {
            None
        }
    }
}
