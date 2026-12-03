//! Running one program to its end or its time limit, whichever comes first.

use std::io::{Read, Write as _};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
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
pub(crate) fn run(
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
            Some(spawned(move || pipe.write_all(&bytes)))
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
    // The program has exited, but a background child may still hold its
    // pipes, so each reader and the writer get only the time the step has left.
    let (Some(stdout), Some(stderr)) = (received(&stdout, deadline)?, received(&stderr, deadline)?)
    else {
        return Ok(None);
    };
    let output = Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    };
    if let Some(writer) = writer {
        let Some(written) = received(&writer, deadline)? else {
            return Ok(None);
        };
        if status.success() {
            written?;
        }
    }
    Ok(Some(output))
}

/// What a helper thread sends back when it ends.
type Pending<T> = Receiver<T>;

fn drain(mut pipe: impl Read + Send + 'static) -> Pending<std::io::Result<Vec<u8>>> {
    spawned(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    })
}

fn spawned<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Pending<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        // The receiver is gone once the step timed out; nobody wants the result.
        let _ = sender.send(work());
    });
    receiver
}

/// What a helper thread produced, or `None` when `deadline` passes first.
fn received<T>(pending: &Pending<T>, deadline: Instant) -> Result<Option<T>> {
    match pending.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(value) => Ok(Some(value)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => Err(anyhow!("a child pipe thread panicked")),
    }
}
