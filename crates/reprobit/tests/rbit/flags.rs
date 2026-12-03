//! `rbit flags`: a one-flag-at-a-time sweep of a step's compiler flags. The fake
//! compiler picks which prepared object to copy from the flags it gets.

use std::fs;

use serde_json::{Value, json};

use super::rewrite::{SAVES_EDI_FIRST, SAVES_ESI_FIRST, coff_function};
use super::{Run, World, succeeds};

/// Copies `main.o2` with `-O2`, `main.g` with `-g`, fails on `-bad`, else copies `main.c`.
const PICKS: &[u8] = b"#!/bin/sh\nalt=\nfor a; do case \"$a\" in -O2) alt=.o2;; -g) [ -z \"$alt\" ] && alt=.g;; -bad) exit 1;; esac; done\nwhile [ $# -gt 2 ]; do shift; done\nif [ -n \"$alt\" ]; then cp \"${1%.c}$alt\" \"$2\"; else cp \"$1\" \"$2\"; fi\n";

/// A project whose step passes `flags` before its source; `main.c`, `main.o2` and
/// `main.g` hold `plain`, `o2` and `g`, and the reference holds the function that matches.
fn flags_world(flags: &[&str], plain: &[u8], o2: &[u8], g: &[u8]) -> World {
    let world = World::with_compiler(PICKS, None);
    let args: Vec<String> = flags
        .iter()
        .map(|flag| format!("{flag:?}"))
        .chain(["\"${SOURCE}/main.c\"".to_owned(), "\"main.obj\"".to_owned()])
        .collect();
    world.edit(
        "reprobit.toml",
        &format!(
            "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [{}]\ninputs = [\"source/main.c\", \"source/main.o2\", \"source/main.g\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n",
            args.join(", ")
        ),
    );
    let project = world.project();
    fs::write(project.join("main.c"), coff_function(plain)).expect("main.c");
    fs::write(project.join("main.o2"), coff_function(o2)).expect("main.o2");
    fs::write(project.join("main.g"), coff_function(g)).expect("main.g");
    fs::write(
        project.join("reference/main.obj"),
        coff_function(SAVES_EDI_FIRST),
    )
    .expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

/// A world whose function matches only with `-O2`.
fn needs_o2() -> World {
    flags_world(&[], SAVES_ESI_FIRST, SAVES_EDI_FIRST, SAVES_ESI_FIRST)
}

/// Runs `rbit flags` on `_f` with `extra` arguments.
fn sweep(world: &World, extra: &[&str]) -> Run {
    let base = ["flags", "--step", "compile.main", "--symbol", "_f"];
    world.rbit(&[&base[..], extra].concat())
}

/// FLAGS-1: adding the one flag the function needs is found.
#[test]
fn flags_1_added_flag_is_found() {
    let world = needs_o2();

    let run = sweep(&world, &["--flag", "-O1", "--flag", "-O2"]);

    let report = succeeds(&run);
    assert_eq!(report["found"], json!({ "add": "-O2" }), "{report}");
    assert_eq!(report["tried"], 3, "{report}");
    assert_eq!(report["stop"], Value::Null, "{report}");
}

/// FLAGS-1: removing the one flag that spoils the function is found, before any addition.
#[test]
fn flags_1_removed_flag_is_found() {
    let world = flags_world(&["-g"], SAVES_EDI_FIRST, SAVES_EDI_FIRST, SAVES_ESI_FIRST);

    let run = sweep(&world, &["--flag", "-O1"]);

    assert_eq!(
        succeeds(&run)["found"],
        json!({ "remove": "-g" }),
        "{}",
        run.json
    );
}

/// FLAGS-2: the sweep stops on its budget, a stall and its timeout, each typed.
#[test]
fn flags_2_sweep_stops_on_limits() {
    let world = needs_o2();
    let candidates = ["--flag", "-O1", "--flag", "-O3", "--flag", "-O2"];
    let stopped = |extra: &[&str], tried: u64, stop: &str| {
        let run = sweep(&world, &[&candidates[..], extra].concat());
        assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
        assert_eq!(run.json["tried"], tried, "{}", run.json);
        assert_eq!(run.json["stop"], stop, "{}", run.json);
    };

    stopped(&["--limit", "2"], 3, "budget");
    stopped(&["--stall", "1"], 2, "stall");
    stopped(&["--timeout", "0"], 1, "timeout");
}

/// FLAGS-3: each trial is reported, a rejected flag carries its error, and nothing is saved.
#[test]
fn flags_3_every_trial_is_reported_none_is_saved() {
    let world = needs_o2();
    let before = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");

    let run = sweep(&world, &["--flag", "-bad", "--flag", "-O2"]);

    let report = succeeds(&run);
    assert_eq!(report["found"], json!({ "add": "-O2" }), "{report}");
    let trials = report["trials"].as_array().expect("trials");
    assert_eq!(trials.len(), 3, "{report}");
    assert_eq!(trials[0]["change"], Value::Null, "{report}");
    assert!(trials[0]["distance"].as_u64().is_some(), "{report}");
    assert_eq!(trials[1]["change"], json!({ "add": "-bad" }), "{report}");
    assert!(trials[1]["error"].is_string(), "{report}");
    assert_eq!(
        fs::read_to_string(world.project().join("reprobit.toml")).expect("project"),
        before
    );
}

/// Adds `flags = [...]` to the fake compiler's catalog entry.
fn catalog_flags(world: &World, list: &str) {
    let path = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&path).expect("catalog");
    let text = text.replace(
        "kind = \"compiler\"\n",
        &format!("kind = \"compiler\"\nflags = {list}\n"),
    );
    fs::write(path, text).expect("catalog");
}

/// FLAGS-4: without `--flag`, the compiler's catalog `flags` are the candidates; `--flag` replaces them.
#[test]
fn flags_4_catalog_flags_are_candidates() {
    let world = needs_o2();
    catalog_flags(&world, "[\"-O1\", \"-O2\"]");

    let run = sweep(&world, &[]);

    let report = succeeds(&run);
    assert_eq!(report["found"], json!({ "add": "-O2" }), "{report}");
    assert_eq!(report["tried"], 3, "{report}");
    let run = sweep(&world, &["--flag", "-O2"]);
    assert_eq!(succeeds(&run)["tried"], 2, "{}", run.json);
}

/// FLAGS-4: every decomp.me platform's members carry candidates, `gc_wii` and `msdos` included.
#[test]
fn flags_4_decompme_platforms_carry_candidates() {
    let world = needs_o2();

    for id in [
        "decompme/gc_wii/mwcc_233_144",
        "decompme/msdos/wcc10.5",
        "decompme/win32/msvc6.0",
    ] {
        let run = world.rbit(&["tool", "info", id]);
        let info = succeeds(&run);
        let flags = info["entry"]["flags"].as_array().expect("flags list");
        assert!(!flags.is_empty(), "{id} has no flags: {info}");
    }
}

/// FLAGS-4: a compiler entry without `flags` leaves the sweep with removals only.
#[test]
fn flags_4_no_catalog_flags_means_no_candidates() {
    let world = needs_o2();

    let run = sweep(&world, &[]);

    assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
    assert_eq!(run.json["tried"], 1, "{}", run.json);
    assert_eq!(run.json["stop"], "exhausted", "{}", run.json);
}
