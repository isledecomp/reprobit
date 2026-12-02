//! A second tool that needs a runner: in a project step and from `rbit tool run`.
//! A fake `docker` on `PATH` records its calls, keeps the stage tar it was
//! given, and answers with a build tree holding the files named in
//! `FAKE_OUTS`.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

use super::{Run, World, succeeds};

const SECOND: &[u8] = b"#!/bin/sh\nexit 0\n";

const DOCKER: &str = "#!/bin/sh\n\
echo \"$@\" >> \"$DOCKER_LOG\"\n\
case \"$1\" in\n\
run)\n\
  d=$(mktemp -d)\n\
  cat > \"$d/in.tar\"\n\
  tar -t -f \"$d/in.tar\" >> \"$DOCKER_LOG.stage\"\n\
  mkdir -p \"$d/out/build\"\n\
  for name in $FAKE_OUTS; do echo built > \"$d/out/build/$name\"; done\n\
  tar -c -f - -C \"$d/out\" build\n\
  rm -rf \"$d\";;\n\
esac\n\
exit 0\n";

/// A world with a second tool `fake-cc2` that runs on `linux-x86_64`, and a
/// fake `docker`.
fn world() -> World {
    let world = World::new();
    let mirror = world.temp.path().join("mirror").join("cc2");
    fs::write(&mirror, SECOND).expect("second tool");
    let catalog = world.temp.path().join("catalog.toml");
    let entry = format!(
        "[tools.fake-cc2]\nkind = \"compiler\"\nsummary = \"A second compiler\"\nversion = \"1\"\nruns = \"linux-x86_64\"\nbin = {{ cc2 = \"cc2\" }}\n\
         [[tools.fake-cc2.get]]\nurl = {url:?}\nsha256 = \"{sha}\"\nas = \"cc2\"\n",
        url = mirror.display().to_string(),
        sha = hex::encode(Sha256::digest(SECOND)),
    );
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog") + &entry,
    )
    .expect("catalog");
    let bin = world.temp.path().join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let docker = bin.join("docker");
    fs::write(&docker, DOCKER).expect("fake docker");
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o755)).expect("executable");
    world
}

/// Runs `rbit --json <args>` with the fake docker first on `PATH`; the fake
/// answers with a build tree holding the files named in `outs`.
fn rbit(world: &World, outs: &str, args: &[&str]) -> Run {
    let path = format!(
        "{}:{}",
        world.temp.path().join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    world.rbit_env(
        &[
            ("PATH", &path),
            ("DOCKER_LOG", &log(world).to_string_lossy()),
            ("FAKE_OUTS", outs),
        ],
        args,
    )
}

fn log(world: &World) -> PathBuf {
    world.temp.path().join("docker.log")
}

/// The container runs the fake docker saw, as argument lines.
fn runs(world: &World) -> Vec<String> {
    fs::read_to_string(log(world))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with("run "))
        .map(str::to_owned)
        .collect()
}

/// The entries of every stage tar the fake docker was given.
fn staged(world: &World) -> String {
    fs::read_to_string(world.temp.path().join("docker.log.stage")).unwrap_or_default()
}

fn root_of(world: &World, id: &str) -> String {
    let info = world.rbit(&["tool", "info", id]);
    succeeds(&info)["installed"]
        .as_str()
        .expect("installed root")
        .to_owned()
}

fn project(extra: &str, steps: &str) -> String {
    format!(
        "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\nrunner = \"docker\"\n{extra}\n\n{steps}\n\
         [[target]]\nid = \"app\"\nartifact = \"app.bin\"\nreference = \"reference/app.bin\"\n"
    )
}

/// BUILD-7: a step of a second tool that needs a container runs in one, with its own install mounted.
#[test]
fn build_7_a_second_tool_runs_in_its_own_container() {
    let world = world();
    world.edit(
        "reprobit.toml",
        &project(
            "tools = [\"fake-cc2\"]",
            "[[step]]\nid = \"one\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.c\", \"app.bin\"]\ninputs = [\"source/main.c\"]\noutputs = [\"app.bin\"]\n\n\
             [[step]]\nid = \"two\"\nprogram = \"fake-cc2:cc2\"\nargs = [\"${TOOLCHAIN}/inc\", \"second.bin\"]\noutputs = [\"second.bin\"]\n",
        ),
    );
    succeeds(&rbit(&world, "", &["setup"]));
    succeeds(&rbit(&world, "second.bin", &["build"]));
    let runs = runs(&world);
    assert_eq!(
        runs.len(),
        1,
        "only the second step needs a container: {runs:?}"
    );
    let second = root_of(&world, "fake-cc2");
    assert!(
        runs[0].contains(&format!("{second}:/r/toolchain:ro")),
        "{second} is not mounted in {}",
        runs[0]
    );
    assert!(
        runs[0].contains(" /r/toolchain/inc second.bin"),
        "{}",
        runs[0]
    );
    assert!(runs[0].contains("--platform linux/amd64"), "{}", runs[0]);
}

fn set_up_run(world: &World) {
    world.edit(
        "reprobit.toml",
        &project(
            "",
            "[[step]]\nid = \"one\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.c\", \"app.bin\"]\ninputs = [\"source/main.c\"]\noutputs = [\"app.bin\"]\n",
        ),
    );
    for name in ["main.c", "sibling.c"] {
        fs::write(world.project().join(name), format!("// {name}\n")).expect("file");
    }
}

/// TOOLS-3: `rbit tool run` stages the current directory for a container tool and writes outputs back.
#[test]
fn tools_3_a_container_tool_runs_from_the_command_line() {
    let world = world();
    set_up_run(&world);
    let run = rbit(
        &world,
        "out.o",
        &["tool", "run", "fake-cc2:cc2", "main.c", "out.o"],
    );
    succeeds(&run);
    let runs = runs(&world);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let second = root_of(&world, "fake-cc2");
    assert!(
        runs[0].contains(&format!("{second}:/r/toolchain:ro")),
        "{}",
        runs[0]
    );
    assert!(
        staged(&world).contains("build/main.c"),
        "{}",
        staged(&world)
    );
    assert_eq!(
        fs::read_to_string(world.project().join("out.o")).expect("out.o was written back"),
        "built\n"
    );
}

/// TOOLS-4: a staged run is given only what its arguments name, and files outside the directory are refused.
#[test]
fn tools_4_a_staged_run_sees_only_the_files_it_is_given() {
    let world = world();
    set_up_run(&world);
    let outside = world.temp.path().join("outside.c");
    fs::write(&outside, "x").expect("outside");
    for name in ["../outside.c", &outside.to_string_lossy()] {
        let run = rbit(&world, "", &["tool", "run", "fake-cc2:cc2", "main.c", name]);
        assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
        assert!(
            run.json["error"]
                .as_str()
                .unwrap_or_default()
                .contains("outside"),
            "{}",
            run.json
        );
        assert!(runs(&world).is_empty(), "a container started for {name}");
    }
    let reference = world.project().join("reference");
    fs::create_dir_all(&reference).expect("reference dir");
    fs::write(reference.join("app.bin"), "ref").expect("reference");
    let run = rbit(
        &world,
        "",
        &["tool", "run", "fake-cc2:cc2", "reference/app.bin"],
    );
    assert_eq!(run.code, 2, "{}\n{}", run.json, run.stderr);
    assert!(
        runs(&world).is_empty(),
        "a container started for a reference"
    );
    succeeds(&rbit(
        &world,
        "",
        &["tool", "run", "fake-cc2:cc2", "main.c"],
    ));
    let seen = staged(&world);
    assert!(seen.contains("main.c"), "{seen}");
    assert!(!seen.contains("sibling.c"), "{seen}");
    assert!(!seen.contains("app.bin"), "{seen}");
}

/// TOOLS-5: a path glued to a flag is staged, and refused when it leaves the directory or is a reference.
#[test]
fn tools_5_a_path_glued_to_a_flag_is_staged_and_checked() {
    let world = world();
    set_up_run(&world);
    let include = world.project().join("include");
    fs::create_dir_all(&include).expect("include dir");
    fs::write(include.join("types.h"), "// types\n").expect("header");
    let outside = world.temp.path().join("outside");
    fs::create_dir_all(&outside).expect("outside dir");
    fs::write(world.temp.path().join("outside.c"), "x").expect("outside");
    let reference = world.project().join("reference");
    fs::create_dir_all(&reference).expect("reference dir");
    fs::write(reference.join("app.bin"), "ref").expect("reference");
    let absolute = format!("-I{}", outside.display());
    for glued in [
        absolute.as_str(),
        "--out=../outside.c",
        "-o../outside.c",
        "--ref=reference/app.bin",
    ] {
        let run = rbit(
            &world,
            "",
            &["tool", "run", "fake-cc2:cc2", glued, "main.c"],
        );
        assert_eq!(run.code, 2, "{glued}: {}\n{}", run.json, run.stderr);
        assert!(runs(&world).is_empty(), "a container started for {glued}");
    }
    succeeds(&rbit(
        &world,
        "",
        &[
            "tool",
            "run",
            "fake-cc2:cc2",
            "-O4,p",
            "-Iinclude",
            "-c",
            "main.c",
        ],
    ));
    let seen = staged(&world);
    assert!(seen.contains("include/types.h"), "{seen}");
    assert!(!seen.contains("sibling.c"), "{seen}");
    let runs = runs(&world);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(
        runs[0].contains(" -O4,p -Iinclude -c main.c"),
        "{}",
        runs[0]
    );
}
