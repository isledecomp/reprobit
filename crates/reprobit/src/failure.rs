//! The typed failure an agent reads from `rbit --json` and from an MCP error.
//! One table serves both paths, so an agent learns once whether to wait and
//! retry or to change its input.

use std::fmt;
use std::io;

use serde_json::{Value, json};

/// A download that failed at the host, after curl's own retries.
#[derive(Debug)]
pub(crate) struct Network {
    pub(crate) message: String,
    /// The host may answer later: it did not resolve, refused, timed out, or
    /// dropped the connection.
    pub(crate) retryable: bool,
}

impl fmt::Display for Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Network {}

/// A call whose arguments do not parse.
#[derive(Debug)]
pub(crate) struct Usage(pub(crate) String);

impl fmt::Display for Usage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Usage {}

/// I/O failures that can clear on their own.
const TRANSIENT_IO: &[io::ErrorKind] = &[
    io::ErrorKind::Interrupted,
    io::ErrorKind::TimedOut,
    io::ErrorKind::WouldBlock,
    io::ErrorKind::ResourceBusy,
    io::ErrorKind::ConnectionReset,
    io::ErrorKind::ConnectionAborted,
];

/// The failure's kind and whether the same call can succeed later unchanged,
/// from the first typed cause in its chain.
fn classify(error: &anyhow::Error) -> (&'static str, bool) {
    for cause in error.chain() {
        if let Some(network) = cause.downcast_ref::<Network>() {
            return ("network", network.retryable);
        }
        if cause.is::<Usage>() {
            return ("usage", false);
        }
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            return ("io", TRANSIENT_IO.contains(&io.kind()));
        }
    }
    ("failed", false)
}

/// `{ error, kind, retryable }` for `error`.
pub(crate) fn json(error: &anyhow::Error) -> Value {
    let (kind, retryable) = classify(error);
    json!({ "error": format!("{error:#}"), "kind": kind, "retryable": retryable })
}
