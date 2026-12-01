#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// A container CLI stand-in whose `info` exits with `code`.
fn fake_cli(directory: &Path, code: i32) -> PathBuf {
    let path = directory.join("docker");
    fs::write(&path, format!("#!/bin/sh\nexit {code}\n")).expect("write fake docker");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make it executable");
    path
}

fn docker(cli: PathBuf) -> Mode {
    Mode::Docker {
        cli,
        windows: true,
        platform: "linux/386",
    }
}

#[test]
fn docker_is_ready_only_when_its_daemon_answers() {
    let directory = tempfile::tempdir().expect("temp dir");
    let up = directory.path().join("up");
    let down = directory.path().join("down");
    fs::create_dir_all(&up).expect("up dir");
    fs::create_dir_all(&down).expect("down dir");
    docker(fake_cli(&up, 0))
        .ready()
        .expect("a daemon that answers is ready");
    let error = docker(fake_cli(&down, 1))
        .ready()
        .expect_err("a stopped daemon is not ready");
    assert!(
        format!("{error:#}").contains("daemon is not reachable"),
        "{error:#}"
    );
}

#[test]
fn runners_without_a_daemon_are_ready() {
    Mode::Host.ready().expect("host needs no daemon");
}
