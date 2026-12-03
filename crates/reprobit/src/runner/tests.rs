#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;

use super::*;
use crate::project::Paths;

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
        image: None,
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

fn paths(source: &str, build: &str, toolchain: &str, temp: &str) -> Paths {
    Paths {
        source: source.into(),
        build: build.into(),
        toolchain: toolchain.into(),
        temp: temp.into(),
    }
}

/// BUILD-24: staging sources keeps a build root that lies inside the source root.
#[test]
fn build_24_a_build_root_inside_the_source_root_survives_staging() {
    let directory = tempfile::tempdir().expect("temp dir");
    let project = directory.path().join("project");
    fs::create_dir_all(&project).expect("project dir");
    fs::write(project.join("a.c"), "x").expect("source");
    let stage = Stage::create(
        &directory.path().join("stage"),
        &project,
        &["a.c".to_owned()],
        directory.path(),
        &paths("/work/src", "/work/src/build", "/work/tc", "/tmp"),
        Mode::Host,
        &directory.path().join("state"),
    )
    .expect("stage");
    assert!(stage.build().is_dir());
    assert!(directory.path().join("stage/work/src/a.c").is_file());
}

/// BUILD-21, BUILD-23: how `[paths]` classify for a Win32 compiler.
#[test]
fn build_21_23_roots_classify_dos_and_posix_paths() {
    use super::stage::{Roots, roots};
    assert_eq!(
        roots(&paths(r"S:\src", r"b:\out", r"T:\tc", r"T:\tmp")).expect("drives"),
        Roots::Drives(vec!['b', 's', 't'])
    );
    assert_eq!(
        roots(&paths("/a/b", "/a/b/build", "/opt/cc", "/tmp")).expect("posix"),
        Roots::Posix
    );
    for bad in [
        paths(r"R:\a", "/b", r"R:\c", r"R:\d"),
        paths("src", "/b", "/c", "/d"),
        paths("/", "/b", "/c", "/d"),
        paths("/usr/src", "/b", "/c", "/d"),
        paths(r"R:\same", r"S:\same", r"R:\c", r"R:\d"),
    ] {
        roots(&bad).expect_err(&format!("{bad:?} is refused"));
    }
}

/// BUILD-11: the project's `image-timeout` wins, then `REPROBIT_IMAGE_TIMEOUT`,
/// then 600 seconds; a malformed variable is an error.
#[test]
fn build_11_image_limit_order() {
    use std::ffi::OsStr;

    use container::image_limit;
    assert_eq!(image_limit(Some(5), Some(OsStr::new("9"))).unwrap(), 5);
    assert_eq!(image_limit(None, Some(OsStr::new("9"))).unwrap(), 9);
    assert_eq!(image_limit(None, None).unwrap(), 600);
    assert!(image_limit(None, Some(OsStr::new("ten"))).is_err());
}
