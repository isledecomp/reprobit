//! Running steps: time limits, containers, one build at a time, the cache
//! key, working directories, and headers behind linked directories.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::{World, succeeds};

/// A project with one step, `compile.main`, whose extra settings are `step`
/// and whose `[toolchain]` has the extra lines `toolchain`.
pub(super) fn project(toolchain: &str, step: &str, rest: &str) -> String {
    format!(
        r#"
name = "demo"

[toolchain]
compiler = "fake-cc"
{toolchain}

[[step]]
id = "compile.main"
program = "cc"
outputs = ["app.bin"]
{step}

[[target]]
id = "app"
artifact = "app.bin"
reference = "reference/app.bin"
{rest}
"#
    )
}

const COPY: &str = r#"args = ["${SOURCE}/main.c", "app.bin"]
inputs = ["source/main.c"]"#;

/// `world` with its fake compiler installed.
pub(super) fn installed(world: World) -> World {
    succeeds(&world.rbit(&["setup"]));
    world
}

pub(super) fn executable(path: &Path, text: &str) {
    fs::write(path, text).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make it executable");
}

/// BUILD-1: a program past its `timeout` is stopped and the step fails.
#[test]
fn build_1_step_that_runs_too_long_is_stopped() {
    let world = installed(World::with_compiler(b"#!/bin/sh\nexec sleep 30\n", None));
    world.edit(
        "reprobit.toml",
        &project("", &format!("{COPY}\ntimeout = 1"), ""),
    );
    let started = Instant::now();
    let run = world.rbit(&["build"]);
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the step ran {:?}",
        started.elapsed()
    );
    let error = run.json["error"].as_str().expect("error text");
    assert!(error.contains("compile.main"), "{error}");
}

/// BUILD-2: a timed-out container step kills its container by name.
#[test]
fn build_2_contained_steps_container_stops_with_it() {
    let world = installed(World::new());
    let bin = world.temp.path().join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let log = world.temp.path().join("docker.log");
    executable(
        &bin.join("docker"),
        "#!/bin/sh\necho \"$@\" >> \"$DOCKER_LOG\"\ncase \"$1\" in run) exec sleep 30;; esac\nexit 0\n",
    );
    world.edit(
        "reprobit.toml",
        &project(
            "runner = \"docker\"\nruns = \"linux-x86_64\"",
            &format!("{COPY}\ntimeout = 1"),
            "",
        ),
    );
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let run = world.rbit_env(
        &[("PATH", &path), ("DOCKER_LOG", &log.to_string_lossy())],
        &["build"],
    );
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    let calls = fs::read_to_string(&log).expect("docker was called");
    let run_line = calls
        .lines()
        .find(|line| line.starts_with("run "))
        .expect("a run call");
    let words: Vec<&str> = run_line.split(' ').collect();
    let name = words
        .iter()
        .position(|word| *word == "--name")
        .map(|at| words[at + 1])
        .expect("the container has a name");
    assert!(
        calls.lines().any(|line| line == format!("kill {name}")),
        "no kill of {name} in:\n{calls}"
    );
}

/// BUILD-8: a step whose program exits while a background child holds its
/// output open is still stopped at the step's `timeout`.
#[test]
fn build_8_deadline_covers_what_step_holds_open() {
    let world = installed(World::with_compiler(
        b"#!/bin/sh\nsleep 30 &\nexit 0\n",
        None,
    ));
    world.edit(
        "reprobit.toml",
        &project("", &format!("{COPY}\ntimeout = 2"), ""),
    );
    let started = Instant::now();
    let run = world.rbit(&["build"]);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "the step ran {:?}",
        started.elapsed()
    );
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    let error = run.json["error"].as_str().expect("error text");
    assert!(error.contains("compile.main"), "{error}");
}

/// Builds a docker project whose steps have `timeout` seconds, with a fake
/// `docker` running `script` after it logs each call to `$DOCKER_LOG`;
/// returns the build's result and the calls the client got.
fn docker_build(timeout: u32, script: &str) -> (super::Run, Vec<String>) {
    docker_project(
        "runs = \"linux-x86_64\"",
        &format!("{COPY}\ntimeout = {timeout}"),
        script,
        &[],
    )
}

/// Builds a docker project with the extra `[toolchain]` lines `toolchain` and
/// step lines `step`, with a fake `docker` running `script` after it logs each
/// call to `$DOCKER_LOG`, and the extra environment `vars`; returns the build's
/// result and the calls the client got.
fn docker_project(
    toolchain: &str,
    step: &str,
    script: &str,
    vars: &[(&str, &str)],
) -> (super::Run, Vec<String>) {
    let world = installed(World::new());
    let bin = world.temp.path().join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let log = world.temp.path().join("docker.log");
    executable(
        &bin.join("docker"),
        &format!("#!/bin/sh\necho \"$@\" >> \"$DOCKER_LOG\"\n{script}"),
    );
    world.edit(
        "reprobit.toml",
        &project(&format!("runner = \"docker\"\n{toolchain}"), step, ""),
    );
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let log = log.to_string_lossy();
    let mut env = vec![("PATH", path.as_str()), ("DOCKER_LOG", &*log)];
    env.extend_from_slice(vars);
    let run = world.rbit_env(&env, &["build"]);
    let calls = fs::read_to_string(&*log).expect("docker was called");
    (run, calls.lines().map(str::to_owned).collect())
}

/// A client that lacks the Wine image and whose image build never exits.
const HANGING_BUILD: &str = "case \"$1\" in image) exit 1;; build) exec sleep 30;; esac\nexit 0\n";

/// Builds a Win32 compiler's step in a container, with POSIX roots, the extra
/// `[toolchain]` lines `toolchain` and environment `vars`, and asserts the
/// build failed within `within` without running any container.
fn image_build_stops(
    toolchain: &str,
    script: &str,
    vars: &[(&str, &str)],
    within: Duration,
) -> Vec<String> {
    let started = Instant::now();
    let (run, calls) = docker_project(
        &format!(
            "runs = \"windows\"\n{toolchain}\n\n[paths]\nsource = \"/src\"\nbuild = \"/build\"\ntoolchain = \"/opt/cc\"\ntemp = \"/tmp\""
        ),
        COPY,
        script,
        vars,
    );
    let took = started.elapsed();
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    assert!(took < within, "took {took:?}");
    assert!(run_names(&calls).is_empty(), "{calls:?}");
    calls
}

/// BUILD-11: an image build past `image-timeout` stops the build before any step runs.
#[test]
fn build_11_image_build_past_limit_is_stopped() {
    let calls = image_build_stops(
        "image-timeout = 1",
        HANGING_BUILD,
        &[],
        Duration::from_secs(12),
    );
    assert!(
        calls.iter().any(|call| call.starts_with("build ")),
        "{calls:?}"
    );
}

/// BUILD-11: an `image inspect` that never answers stops the build after 15 seconds.
#[test]
fn build_11_image_inspect_that_hangs_is_stopped() {
    image_build_stops(
        "",
        "case \"$1\" in image) exec sleep 60;; esac\nexit 0\n",
        &[],
        Duration::from_secs(27),
    );
}

/// BUILD-11: `REPROBIT_IMAGE_TIMEOUT` sets the limit when the project does not.
#[test]
fn build_11_environment_sets_image_limit() {
    image_build_stops(
        "",
        HANGING_BUILD,
        &[("REPROBIT_IMAGE_TIMEOUT", "1")],
        Duration::from_secs(12),
    );
}

/// BUILD-11: the project's `image-timeout` wins over the environment.
#[test]
fn build_11_project_image_limit_wins() {
    image_build_stops(
        "image-timeout = 1",
        HANGING_BUILD,
        &[("REPROBIT_IMAGE_TIMEOUT", "600")],
        Duration::from_secs(12),
    );
}

/// The container names a client was asked to `run`, in order.
fn run_names(calls: &[String]) -> Vec<String> {
    calls
        .iter()
        .filter(|line| line.starts_with("run "))
        .map(|line| {
            let words: Vec<&str> = line.split(' ').collect();
            let at = words.iter().position(|word| *word == "--name");
            words[at.expect("a --name") + 1].to_owned()
        })
        .collect()
}

/// A client whose `run` exits `status` and whose `inspect` exits `inspect`.
fn client(status: u32, inspect: u32) -> String {
    format!("case \"$1\" in run) exit {status};; inspect) exit {inspect};; esac\nexit 0\n")
}

/// BUILD-9: a client that exits 137 on both runs, with its container gone,
/// fails the step after exactly two runs, under two names.
#[test]
fn build_9_container_that_vanishes_twice_fails_step() {
    let (run, calls) = docker_build(20, &client(137, 1));
    let names = run_names(&calls);
    assert_eq!(names.len(), 2, "{calls:?}");
    assert_ne!(names[0], names[1]);
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    let error = run.json["error"].as_str().expect("error text");
    assert!(error.contains("compile.main"), "{error}");
    assert!(error.contains(&names[1]), "{error}");
}

/// BUILD-9: a client that exits 137 or 125 once, with its container gone, is
/// run again, and that run's success is the step's.
#[test]
fn build_9_container_that_vanishes_once_is_retried() {
    for status in [137, 125] {
        let (run, calls) = docker_build(
            20,
            &format!(
                "case \"$1\" in run) if [ ! -e \"$DOCKER_LOG.seen\" ]; then : > \"$DOCKER_LOG.seen\"; exit {status}; fi;; inspect) exit 1;; esac\nexit 0\n"
            ),
        );
        assert_eq!(run_names(&calls).len(), 2, "status {status}: {calls:?}");
        let error = run.json["error"].as_str().unwrap_or_default();
        assert!(!error.contains("vanished"), "{error}");
    }
}

/// BUILD-9: a client that exits 137 or 125 with its container still present
/// is not retried, and the container is removed.
#[test]
fn build_9_container_that_is_present_is_not_retried() {
    for status in [137, 125] {
        let (run, calls) = docker_build(20, &client(status, 0));
        let names = run_names(&calls);
        assert_eq!(names.len(), 1, "status {status}: {calls:?}");
        assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
        assert!(
            calls.contains(&format!("rm -f {}", names[0])),
            "status {status}: {calls:?}"
        );
    }
}

/// BUILD-10: the container is removed after a timeout kill, a failed step and
/// a successful one.
#[test]
fn build_10_no_container_outlives_step() {
    let cases = [
        (
            1,
            "case \"$1\" in run) exec sleep 30;; esac\nexit 0\n".to_owned(),
        ),
        (20, client(1, 1)),
        (20, client(0, 1)),
    ];
    for (timeout, script) in cases {
        let (_, calls) = docker_build(timeout, &script);
        let names = run_names(&calls);
        assert_eq!(names.len(), 1, "{script}: {calls:?}");
        assert!(
            calls.contains(&format!("rm -f {}", names[0])),
            "{script}: {calls:?}"
        );
    }
}

/// BUILD-26: a container whose pid is dead is removed before the first step;
/// one whose pid is alive is not.
#[test]
fn build_26_dead_rbits_container_is_removed() {
    let live = std::process::id();
    let script = format!(
        "case \"$1\" in ps) echo reprobit-999999-0; echo reprobit-{live}-0; echo other-1-0;; esac\nexit 0\n"
    );
    let (_, calls) = docker_build(20, &script);
    assert!(
        calls.iter().any(|call| call == "rm -f reprobit-999999-0"),
        "{calls:?}"
    );
    for kept in [
        format!("rm -f reprobit-{live}-0"),
        "rm -f other-1-0".to_owned(),
    ] {
        assert!(!calls.contains(&kept), "{kept}: {calls:?}");
    }
    let ps = calls.iter().position(|c| c.starts_with("ps ")).expect("ps");
    let first_run = calls
        .iter()
        .position(|c| c.starts_with("run "))
        .expect("run");
    assert!(ps < first_run, "{calls:?}");
}

/// BUILD-26: a container whose pid `kill -0` may not signal, as a sandbox answers for every
/// process it did not start, is kept.
#[test]
fn build_26_unsignalable_pid_counts_as_live() {
    let (_, calls) = docker_build(20, "case \"$1\" in ps) echo reprobit-1-0;; esac\nexit 0\n");
    assert!(
        calls.iter().any(|call| call.starts_with("ps ")),
        "{calls:?}"
    );
    assert!(
        !calls.contains(&"rm -f reprobit-1-0".to_owned()),
        "{calls:?}"
    );
}

/// BUILD-26: a sweep whose listing fails leaves the build unharmed.
#[test]
fn build_26_failed_listing_does_not_fail_build() {
    let (run, calls) = docker_build(20, "case \"$1\" in ps) exit 1;; esac\nexit 0\n");
    assert_eq!(run_names(&calls).len(), 1, "{calls:?}");
    let error = run.json["error"].as_str().unwrap_or_default();
    assert!(!error.contains("ps"), "{error}");
}

/// BUILD-9: only 125 and 137 can mean a vanished container; any other
/// failure of the client is the step's own and is not retried, even if
/// `inspect` would fail.
#[test]
fn build_9_other_client_failures_are_not_retried() {
    for status in [1, 126] {
        let (run, calls) = docker_build(20, &client(status, 1));
        assert_eq!(run_names(&calls).len(), 1, "status {status}: {calls:?}");
        assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    }
}

/// BUILD-3: a second build waits for the first instead of sharing its stage.
#[test]
fn build_3_one_build_at_time_per_project() {
    let world = installed(World::with_compiler(
        b"#!/bin/sh\necho start >> \"$STEP_LOG\"\nsleep 1\necho end >> \"$STEP_LOG\"\nwhile [ $# -gt 2 ]; do shift; done\ncp \"$1\" \"$2\"\n",
        None,
    ));
    let log = world.temp.path().join("steps.log");
    let spawn = || {
        world
            .command()
            .env("STEP_LOG", &log)
            .args(["--json", "build"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("rbit starts")
    };
    let (mut first, mut second) = (spawn(), spawn());
    assert!(first.wait().expect("first build").success());
    assert!(second.wait().expect("second build").success());
    let lines: Vec<String> = fs::read_to_string(&log)
        .expect("the step ran")
        .lines()
        .map(str::to_owned)
        .collect();
    for pair in lines.chunks(2) {
        assert_eq!(pair, ["start", "end"], "steps overlapped: {lines:?}");
    }
}

/// BUILD-4: a `[paths]` change reruns the step.
#[test]
fn build_4_compilers_paths_key_step_cache() {
    let world = installed(World::new());
    world.edit("reprobit.toml", &project("", COPY, ""));
    succeeds(&world.rbit(&["build"]));
    assert_eq!(
        succeeds(&world.rbit(&["build"]))["steps"][0]["cached"],
        true,
        "an unchanged build comes from the cache"
    );
    world.edit(
        "reprobit.toml",
        &project(
            "",
            COPY,
            "[paths]\nsource = \"/src\"\nbuild = \"/out\"\ntoolchain = \"/tc\"\ntemp = \"/scratch\"",
        ),
    );
    assert_eq!(
        succeeds(&world.rbit(&["build"]))["steps"][0]["cached"],
        false
    );
}

/// BUILD-5: relative arguments resolve from the step's `cwd`.
#[test]
fn build_5_steps_working_directory() {
    let world = installed(World::new());
    fs::create_dir_all(world.project().join("sub")).expect("sub dir");
    world.edit("sub/data.txt", "original program\n");
    world.edit(
        "reprobit.toml",
        &project(
            "",
            "args = [\"data.txt\", \"${BUILD}/app.bin\"]\ninputs = [\"source/sub/data.txt\"]\ncwd = \"source/sub\"",
            "",
        ),
    );
    succeeds(&world.rbit(&["build"]));
}

/// BUILD-5: a `cwd` outside `source/` and `build/` is refused.
#[test]
fn build_5_cwd_outside_stage_is_refused() {
    let world = installed(World::new());
    world.edit(
        "reprobit.toml",
        &project("", &format!("{COPY}\ncwd = \"elsewhere\""), ""),
    );
    let run = world.rbit(&["build"]);
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    let error = run.json["error"].as_str().expect("error text");
    assert!(
        error.contains("compile.main") && error.contains("elsewhere"),
        "{error}"
    );
}

/// BUILD-6: headers behind a linked directory are staged; a loop is walked once.
#[test]
fn build_6_headers_behind_linked_directory_are_staged() {
    let world = installed(World::new());
    let shared = world.temp.path().join("shared");
    fs::create_dir_all(&shared).expect("shared dir");
    fs::write(shared.join("x.h"), "int x;\n").expect("header");
    symlink(&shared, world.project().join("inc")).expect("link to headers");
    symlink(".", world.project().join("again")).expect("link back to the root");
    world.edit(
        "reprobit.toml",
        &project("", "args = [\"${SOURCE}/inc/x.h\", \"app.bin\"]", ""),
    );
    succeeds(&world.rbit(&["build"]));
}

/// A project with a nested project `scratch` holding the header `y.h`.
fn nested(step: &str) -> World {
    let world = installed(World::new());
    let scratch = world.project().join("scratch");
    fs::create_dir_all(&scratch).expect("scratch dir");
    fs::write(scratch.join("reprobit.toml"), "").expect("nested project");
    fs::write(scratch.join("y.h"), "int y;\n").expect("header");
    world.edit("reprobit.toml", &project("", step, ""));
    world
}

/// BUILD-25: a nested project's header that cannot be read does not fail the build, as
/// one deleted mid-scan by a throwaway project did.
#[test]
fn build_25_unreadable_header_in_nested_project_is_not_read() {
    let world = nested(COPY);
    let header = world.project().join("scratch/y.h");
    fs::set_permissions(&header, fs::Permissions::from_mode(0o000)).expect("chmod");
    let run = world.rbit(&["build"]);
    fs::set_permissions(&header, fs::Permissions::from_mode(0o644)).expect("chmod back");
    succeeds(&run);
}

/// BUILD-25: a nested project's header is not staged.
#[test]
fn build_25_nested_projects_header_is_not_staged() {
    let world = nested("args = [\"${SOURCE}/scratch/y.h\", \"app.bin\"]");
    let run = world.rbit(&["build"]);
    assert_ne!(run.code, 0, "{}\n{}", run.json, run.stderr);
}
