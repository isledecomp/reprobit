//! Running one program to its end or its time limit, whichever comes first.

use std::io::{Read, Write as _};
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};

/// How often a running program is checked for exit. Each check is one
/// `waitpid` with `WNOHANG`, so the wait costs no measurable CPU.
const POLL: Duration = Duration::from_millis(10);

/// Runs `command` with `stdin` fed to it (or no input), collecting stdout and
/// stderr. Returns `None` when it ran past `limit` and was killed.
///
/// A write error on stdin counts only when the program succeeded, since a
/// program that failed may stop reading early and its status says why.
pub(super) fn run(
    mut command: Command,
    stdin: Option<Vec<u8>>,
    limit: Duration,
) -> Result<Option<Output>> {
    let piped = if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = command
        .stdin(piped)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let writer = match stdin {
        Some(bytes) => {
            let mut pipe = child.stdin.take().context("child stdin")?;
            Some(thread::spawn(move || pipe.write_all(&bytes)))
        }
        None => None,
    };
    let stdout = drain(child.stdout.take().context("child stdout")?);
    let stderr = drain(child.stderr.take().context("child stderr")?);
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            // A grandchild may still hold the pipes open, so the readers are
            // left to end with it rather than joined.
            return Ok(None);
        }
        thread::sleep(POLL);
    };
    let output = Output {
        status,
        stdout: joined(stdout)??,
        stderr: joined(stderr)??,
    };
    if let Some(writer) = writer {
        let written = joined(writer)?;
        if status.success() {
            written?;
        }
    }
    Ok(Some(output))
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<std::io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    })
}

fn joined<T>(handle: JoinHandle<T>) -> Result<T> {
    handle
        .join()
        .map_err(|_| anyhow!("a child pipe thread panicked"))
}
