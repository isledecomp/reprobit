//! The strings a Win32 compiler in a container sees: POSIX and DOS roots,
//! drive letters, and the default spellings, read off the command line the
//! container client is given.

use std::fs;

use super::build::{executable, installed, project};
use super::{Run, World};

/// A container client that records each `run` as one line per argument,
/// ended by a line `END`, lists the stage it is sent into `$DOCKER_LOG.stage`,
/// and then exits without building anything.
const RECORDER: &str = "#!/bin/sh\n\
case \"$1\" in run) { printf '%s\\n' \"$@\"; echo END; } >> \"$DOCKER_LOG\"; tar -t -f - >> \"$DOCKER_LOG.stage\";; esac\nexit 0\n";

/// What the container client was asked to run, split on its arguments.
struct Launch {
    run: Run,
    args: Vec<String>,
    /// The entries of the stage sent to the first `run`, without a trailing `/`.
    stage: Vec<String>,
}

impl Launch {
    fn shell_at(&self) -> usize {
        self.args
            .iter()
            .position(|word| word == "-c")
            .expect("sh -c")
    }

    /// The arguments after the shell script: the build tree below the
    /// stage, the working directory, the program, then its arguments.
    fn after_script(&self) -> &[String] {
        &self.args[self.shell_at() + 2..]
    }

    fn script(&self) -> &str {
        &self.args[self.shell_at() + 1]
    }

    /// The `-v` values.
    fn mounts(&self) -> Vec<&str> {
        self.args
            .windows(2)
            .filter(|pair| pair[0] == "-v")
            .map(|pair| pair[1].as_str())
            .collect()
    }
}

/// Builds `step` (extra step lines) with `paths` (a `[paths]` table body,
/// empty for none) against a container client that records its launch.
fn launch(paths: &str, step: &str) -> Launch {
    let world = installed(World::new());
    let bin = world.temp.path().join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let log = world.temp.path().join("docker.log");
    executable(&bin.join("docker"), RECORDER);
    let table = if paths.is_empty() {
        String::new()
    } else {
        format!("[paths]\n{paths}")
    };
    world.edit(
        "reprobit.toml",
        &project(
            "runner = \"docker\"\nruns = \"windows\"",
            &format!("inputs = [\"source/main.c\"]\n{step}"),
            &table,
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
    let calls = fs::read_to_string(&log).unwrap_or_default();
    let args = calls
        .lines()
        .take_while(|line| *line != "END")
        .map(str::to_owned)
        .collect();
    let stage = fs::read_to_string(log.with_extension("log.stage"))
        .unwrap_or_default()
        .lines()
        .map(|entry| entry.trim_end_matches('/').to_owned())
        .collect();
    Launch { run, args, stage }
}

const POSIX: &str = "source = \"/Users/me/game\"\nbuild = \"/Users/me/game/build\"\ntoolchain = \"/opt/cc\"\ntemp = \"/tmp\"";

/// BUILD-20: POSIX roots reach a Win32 compiler as literal paths.
#[test]
fn build_20_posix_roots_reach_a_win32_compiler_unchanged() {
    let launch = launch(
        POSIX,
        "args = [\"-I${SOURCE}/include\", \"-o\", \"${BUILD}/x.o\", \"src/x.c\"]\ncwd = \"source\"",
    );
    assert!(
        launch.args.contains(&"run".to_owned()),
        "{}\n{}",
        launch.run.json,
        launch.run.stderr
    );
    let [build, from, program, rest @ ..] = launch.after_script() else {
        panic!("{:?}", launch.args)
    };
    assert_eq!(build, "Users/me/game/build");
    assert_eq!(from, "Users/me/game");
    assert_eq!(program, "/opt/cc/cc");
    assert_eq!(
        rest,
        [
            "-I/Users/me/game/include",
            "-o",
            "/Users/me/game/build/x.o",
            "src/x.c"
        ]
    );
    let script = launch.script();
    assert!(
        script.contains("tar -x --no-overwrite-dir -f - -C /"),
        "{script}"
    );
    assert!(script.contains("cd \"/$1\""), "{script}");
    assert!(script.contains("ln -sfn / /wine/dosdevices/z:"), "{script}");
    assert!(!script.contains("/r"), "{script}");
    assert_eq!(launch.mounts().len(), 1);
    assert!(
        launch.mounts()[0].ends_with(":/opt/cc:ro"),
        "{:?}",
        launch.mounts()
    );
}

/// BUILD-21: each root may use its own drive letter.
#[test]
fn build_21_roots_may_use_different_drive_letters() {
    let launch = launch(
        "source = 'S:\\src'\nbuild = 'B:\\out'\ntoolchain = 'T:\\tc'\ntemp = 'T:\\tmp'",
        "args = ['${SOURCE}', '${BUILD}', '${TOOLCHAIN}', '${TEMP}']",
    );
    let script = launch.script();
    for letter in ["s", "b", "t"] {
        assert!(
            script.contains(&format!("ln -sfn /r /wine/dosdevices/{letter}:")),
            "{script}"
        );
    }
    let [_, _, program, rest @ ..] = launch.after_script() else {
        panic!("{:?}", launch.args)
    };
    assert_eq!(program, "T:\\tc\\cc");
    assert_eq!(rest, ["S:\\src", "B:\\out", "T:\\tc", "T:\\tmp"]);
}

/// BUILD-22: without `[paths]` the launch is the one projects always had.
#[test]
fn build_22_default_spellings_do_not_change() {
    let launch = launch("", "args = ['${SOURCE}', '${BUILD}']");
    assert_eq!(
        launch.script(),
        "tar -x -f - -C /r && cd \"/r/$1\" && shift && ln -sfn /r /wine/dosdevices/r: && wine \"$@\" >&2; status=$?; \
         cd /r && tar -c -f - \"$0\"; exit $status"
    );
    assert!(
        launch.mounts()[0].ends_with(":/r/toolchain:ro"),
        "{:?}",
        launch.mounts()
    );
    let [build, from, program, rest @ ..] = launch.after_script() else {
        panic!("{:?}", launch.args)
    };
    assert_eq!((build.as_str(), from.as_str()), ("build", "build"));
    assert_eq!(program, "R:\\toolchain\\cc");
    assert_eq!(rest, ["R:\\source", "R:\\build"]);
}

/// BUILD-23: mixed or reserved roots fail before a step runs.
#[test]
fn build_23_mixed_or_unusable_roots_are_refused() {
    let mixed = launch(
        "source = 'R:\\source'\nbuild = '/build'\ntoolchain = 'R:\\toolchain'\ntemp = 'R:\\tmp'",
        "args = []",
    );
    assert_eq!(mixed.run.code, 2, "{}", mixed.run.stderr);
    let error = mixed.run.json["error"].as_str().expect("error text");
    assert!(error.contains("all DOS or all POSIX"), "{error}");
    assert!(mixed.args.is_empty(), "no container started");

    let reserved = launch(
        "source = '/etc/x'\nbuild = '/wine/b'\ntoolchain = '/opt/cc'\ntemp = '/tmp'",
        "args = []",
    );
    assert_eq!(reserved.run.code, 2, "{}", reserved.run.stderr);
    let error = reserved.run.json["error"].as_str().expect("error text");
    assert!(error.contains("`etc`"), "{error}");
    assert!(reserved.args.is_empty(), "no container started");
}

/// BUILD-24: build and temp roots inside the source root reach the container
/// beside the staged sources. A step's outputs recreate the build root, so the
/// temp root is the one nothing else would bring back.
#[test]
fn build_24_roots_inside_the_source_root_reach_the_container() {
    let launch = launch(
        "source = \"/Users/me/game\"\nbuild = \"/Users/me/game/build\"\ntoolchain = \"/opt/cc\"\ntemp = \"/Users/me/game/tmp\"",
        "args = [\"src/x.c\"]\ncwd = \"source\"",
    );

    assert!(
        launch.args.contains(&"run".to_owned()),
        "{}\n{}",
        launch.run.json,
        launch.run.stderr
    );
    for entry in [
        "Users/me/game/build",
        "Users/me/game/tmp",
        "Users/me/game/main.c",
    ] {
        assert!(
            launch
                .stage
                .iter()
                .any(|staged| staged.trim_start_matches("./") == entry),
            "{entry} not in {:?}",
            launch.stage
        );
    }
}
