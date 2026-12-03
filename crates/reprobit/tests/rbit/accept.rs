//! ACCEPT-1 and ACCEPT-2: `--accept` on grind and flags rebuilds the whole unit and
//! refuses a change that costs another function its match. The fake compiler copies
//! `main.o2` when it gets `-O2` or a prelude's `-include`, else `main.c`.

use std::fs;

use serde_json::{Value, json};

use super::hooks::hook_key;
use super::score::{ONE, TWO, ZERO, object};
use super::{Run, World, succeeds};

const PICKS: &[u8] = b"#!/bin/sh\nalt=\nfor a; do case \"$a\" in -O2|-include) alt=.o2;; esac; done\nwhile [ $# -gt 2 ]; do shift; done\nif [ -n \"$alt\" ]; then cp \"${1%.c}$alt\" \"$2\"; else cp \"$1\" \"$2\"; fi\n";

/// A step compiling `_f`, `_g` and `_h` against a reference of `ONE`, `ZERO`, `ZERO`.
/// `_f` matches only from `main.o2`, `_h` never, and `_g` from `main.o2` when `safe`.
fn accept_world(safe: bool) -> World {
    let world = World::with_compiler(PICKS, None);
    world.edit(
        "reprobit.toml",
        "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.c\", \"main.obj\"]\ninputs = [\"source/main.c\", \"source/main.o2\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n",
    );
    let project = world.project();
    let unit = |f: &[u8], g: &[u8]| object(&[("_f", f, None), ("_g", g, None), ("_h", ONE, None)]);
    fs::write(project.join("main.c"), unit(TWO, ZERO)).expect("main.c");
    fs::write(
        project.join("main.o2"),
        unit(ONE, if safe { ZERO } else { TWO }),
    )
    .expect("main.o2");
    fs::write(
        project.join("reference/main.obj"),
        object(&[("_f", ONE, None), ("_g", ZERO, None), ("_h", ZERO, None)]),
    )
    .expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

fn flags(world: &World) -> Run {
    world.rbit(&[
        "flags",
        "--step",
        "compile.main",
        "--symbol",
        "_f",
        "--flag",
        "-O2",
        "--accept",
    ])
}

fn grind(world: &World) -> Run {
    world.rbit(&[
        "grind",
        "--step",
        "compile.main",
        "--symbol",
        "_f",
        "--family",
        "forward",
        "--accept",
    ])
}

fn project(world: &World) -> String {
    fs::read_to_string(world.project().join("reprobit.toml")).expect("project")
}

/// Asserts `run` was refused for costing `_g` its match, and saved nothing.
fn refused(run: &Run, world: &World, before: &str) {
    assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
    assert_eq!(run.json["accepted"], false, "{}", run.json);
    assert_eq!(run.json["regressed"], json!(["_g"]), "{}", run.json);
    assert_eq!(project(world), before);
}

/// ACCEPT-1: a flag that keeps every other match is saved.
#[test]
fn accept_1_flag_that_keeps_unit_is_saved() {
    let world = accept_world(true);

    let run = flags(&world);

    let report = succeeds(&run);
    assert_eq!(report["accepted"], true, "{report}");
    assert_eq!(report["regressed"], json!([]), "{report}");
    assert!(project(&world).contains("\"-O2\""), "{}", project(&world));
    let again = world.rbit(&[
        "flags",
        "--step",
        "compile.main",
        "--symbol",
        "_f",
        "--flag",
        "-g",
    ]);
    assert_eq!(succeeds(&again)["already_matches"], true, "{}", again.json);
}

/// ACCEPT-1: a prelude that keeps every other match is saved.
#[test]
fn accept_1_prelude_that_keeps_unit_is_saved() {
    let world = accept_world(true);

    let run = grind(&world);

    let report = succeeds(&run);
    assert_eq!(report["accepted"], true, "{report}");
    assert_eq!(report["regressed"], json!([]), "{report}");
    assert!(project(&world).contains("prelude"), "{}", project(&world));
}

/// ACCEPT-2: a flag that costs `_g` its match is refused.
#[test]
fn accept_2_flag_that_breaks_another_function_is_refused() {
    let world = accept_world(false);
    let before = project(&world);

    let run = flags(&world);

    refused(&run, &world, &before);
    assert_eq!(run.json["found"], json!({ "add": "-O2" }), "{}", run.json);
}

/// ACCEPT-2: a prelude that costs `_g` its match is refused.
#[test]
fn accept_2_prelude_that_breaks_another_function_is_refused() {
    let world = accept_world(false);
    let before = project(&world);

    let run = grind(&world);

    refused(&run, &world, &before);
    assert_ne!(run.json["found"], Value::Null, "{}", run.json);
}

/// Hooks the add-on `script` into `world` at `key`.
fn hooked(world: &World, key: &str, value: &str, script: &str) {
    world.addon(script.as_bytes(), "");
    hook_key(world, key, value);
    succeeds(&world.rbit(&["setup"]));
}

/// ADDON-23: a flag after which a verdict hook demotes `_g` costs `_g` its match.
#[test]
fn addon_23_accept_refuses_change_demoted_by_verdict_hook() {
    let world = accept_world(true);
    hooked(
        &world,
        "verdict",
        "[\"fake-addon\"]",
        r#"function verdict(input)
             if input.symbol == "_g" and string.byte(input.built:bytes("_f"), 2) == 1 then
               return "demoted after the change"
             end
           end"#,
    );
    let before = project(&world);

    let run = flags(&world);

    refused(&run, &world, &before);
}

/// ADDON-19: a flag trial's distance is the score add-on's.
#[test]
fn addon_19_flags_trial_distance_is_score() {
    let world = accept_world(true);
    hooked(
        &world,
        "score",
        "\"fake-addon\"",
        "function score(input) return 7 end",
    );

    let run = world.rbit(&[
        "flags",
        "--step",
        "compile.main",
        "--symbol",
        "_f",
        "--flag",
        "-O2",
    ]);

    let report = succeeds(&run);
    assert_eq!(report["trials"][0]["distance"], 7, "{report}");
}
