//! WORK-1 to WORK-11: a worker claims a function, gets its context, and submits source for
//! a typed verdict.

use std::fs;

use serde_json::{Value, json};

use super::score::{
    LOAD, ONE, RETURN, SET_ONE, SET_TWO, SPLAT_MAP, TWO, UNIT_PROJECT, ZERO, linked_world,
    mips_object, object, unit_world,
};
use super::{Run, World, succeeds};

/// `_kept` matches with `_dup` as its twin, `_near` is one immediate off, `_caller` loads
/// `_near`, and `_gone` loads `_a`.
fn built_world() -> World {
    let world = unit_world(
        &object(&[
            ("_kept", ZERO, None),
            ("_dup", ZERO, None),
            ("_near", ONE, None),
            ("_caller", LOAD, Some("_near")),
            ("_gone", LOAD, Some("_a")),
        ]),
        &object(&[("_kept", ZERO, None), ("_near", TWO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

fn claim(world: &World, extra: &[&str]) -> Value {
    let mut args = vec!["claim"];
    args.extend(extra);
    succeeds(&world.rbit(&args)).clone()
}

fn submit(world: &World, claim: &Value, source: &[u8]) -> Run {
    let id = claim["claim"].as_str().expect("claim id");
    fs::write(world.project().join("attempt.c"), source).expect("attempt");
    world.rbit(&["submit", "--claim", id, "--source", "attempt.c"])
}

fn verdict(run: &Run) -> Value {
    succeeds(run)["verdict"].clone()
}

fn logged(world: &World) -> usize {
    fs::read_to_string(world.project().join(".reprobit/work/attempts.jsonl"))
        .map_or(0, |text| text.lines().count())
}

fn log(world: &World, lines: &[Value]) {
    let dir = world.project().join(".reprobit/work");
    fs::create_dir_all(&dir).expect("work dir");
    let text: String = lines.iter().map(|line| line.to_string() + "\n").collect();
    fs::write(dir.join("attempts.jsonl"), text).expect("log");
}

#[test]
fn work_1_claim_carries_function_context() {
    let world = built_world();

    let near = claim(&world, &["--name", "_near"]);
    let gone = claim(&world, &["--name", "_gone"]);
    let dup = claim(&world, &["--name", "_dup"]);

    assert_eq!(
        (&near["unit"], &near["name"]),
        (&json!("compile.main"), &json!("_near"))
    );
    assert_eq!(near["source"], "main.c");
    assert_eq!(near["callers"], json!(["_caller"]));
    assert!(
        near["assembly"].as_array().is_some_and(|lines| lines
            .iter()
            .any(|line| line.as_str().is_some_and(|text| text.contains("mov")))),
        "{near}"
    );
    assert_eq!(near["attempts"], json!([]));
    assert_eq!(near["budget"]["left"], 25);
    assert_eq!(gone["data"], json!(["_a"]));
    assert_eq!(
        dup["twin"],
        json!({"unit": "compile.main", "name": "_kept", "source": "main.c"})
    );
}

#[test]
/// WORK-2.
fn work_2_parallel_claims_never_collide() {
    let world = unit_world(
        &object(&[("_a", ONE, None), ("_b", TWO, None), ("_c", ZERO, None)]),
        &object(&[("_z", ZERO, None)]),
    );

    #[expect(
        clippy::needless_collect,
        reason = "every worker must start before the first join, or the claims run one by one"
    )]
    let claims: Vec<Value> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..6).map(|_| scope.spawn(|| claim(&world, &[]))).collect();
        workers
            .into_iter()
            .map(|worker| worker.join().expect("worker"))
            .collect()
    });

    let mut names: Vec<&str> = claims
        .iter()
        .filter(|claim| !claim["claim"].is_null())
        .map(|claim| claim["name"].as_str().expect("name"))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["_a", "_b", "_c"], "{claims:?}");
}

#[test]
/// WORK-3.
fn work_3_submission_gets_typed_verdict() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near"]);
    let original = fs::read(world.project().join("main.c")).expect("source");

    let off = submit(
        &world,
        &held,
        &object(&[("_near", TWO, None), ("_kept", ZERO, None)]),
    );
    let exact = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&off), "near");
    assert_eq!(off.json["distance"], 1);
    assert_eq!(off.json["max_distance"], 200);
    assert_eq!(verdict(&exact), "exact");
    assert_eq!(logged(&world), 2);
    assert_eq!(
        fs::read(world.project().join("main.c")).expect("source"),
        original
    );
}

#[test]
/// WORK-3.
fn work_3_missing_function_and_closed_claim() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near"]);

    let missing = submit(&world, &held, &object(&[("_other", ONE, None)]));
    succeeds(&submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    ));
    let closed = submit(
        &world,
        &held,
        &object(&[("_near", TWO, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&missing), "missing");
    assert_eq!(closed.code, 2, "{}", closed.json);
}

#[test]
/// WORK-4.
fn work_4_spent_budget_stops() {
    let world = built_world();
    let line = json!({"unit": "compile.main", "name": "_near"});
    log(&world, &vec![line; 25]);
    let held = claim(&world, &["--name", "_near"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "stop");
    assert_eq!(run.json["reason"], "budget");
    assert_eq!(logged(&world), 25);
}

#[test]
/// WORK-4.
fn work_4_expired_claim_stops() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near", "--timeout", "0"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "stop");
    assert_eq!(run.json["reason"], "timeout");
}

#[test]
/// WORK-4.
fn work_4_stalled_function_stops() {
    let world = built_world();
    let at = |distance: u64| json!({"unit": "compile.main", "name": "_near", "distance": distance});
    let mut lines = vec![at(5)];
    lines.extend([5, 6, 7, 5, 9, 6, 5, 8].map(at));
    log(&world, &lines);
    let held = claim(&world, &["--name", "_near"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "stop");
    assert_eq!(run.json["reason"], "stall");
}

#[test]
/// WORK-4.
fn work_4_seven_stalled_attempts_go_on() {
    let world = built_world();
    let at = |distance: u64| json!({"unit": "compile.main", "name": "_near", "distance": distance});
    let mut lines = vec![at(5)];
    lines.extend([6; 7].map(at));
    log(&world, &lines);
    let held = claim(&world, &["--name", "_near"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "exact");
}

#[test]
/// WORK-5.
fn work_5_repeated_source_is_not_rebuilt() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near"]);
    let source = object(&[("_near", TWO, None), ("_kept", ZERO, None)]);

    submit(&world, &held, &source);
    let again = submit(&world, &held, &source);

    assert_eq!(verdict(&again), "repeat");
    assert_eq!(logged(&world), 1);
}

#[test]
/// WORK-6.
fn work_6_loop_runs_over_mcp() {
    let world = built_world();
    let dir = world.project().to_string_lossy().into_owned();
    let reply = |name: &str, arguments: Value| -> Value {
        let replies = super::mcp::session(
            &world,
            &[(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )],
        );
        let text = replies[0]["content"][0]["text"].as_str().expect("text");
        serde_json::from_str(text).expect("JSON reply")
    };
    fs::write(
        world.project().join("attempt.c"),
        object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    )
    .expect("attempt");

    let held = reply("claim", json!({ "dir": dir, "name": "_near" }));
    let id = held["claim"].as_str().expect("claim id");
    let judged = reply(
        "submit",
        json!({ "dir": dir, "claim": id, "source": world.project().join("attempt.c") }),
    );
    let listed = reply("triage", json!({ "dir": dir }));

    assert_eq!(held["name"], "_near");
    assert_eq!(judged["verdict"], "exact");
    assert!(listed["functions"].is_array(), "{listed}");
}

/// `count` attempts at `_near`, each lower than the last, so none stalls.
fn falling(count: u64) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"unit": "compile.main", "name": "_near", "verdict": "different", "distance": 100 - at}))
        .collect()
}

#[test]
/// WORK-7.
fn work_7_stop_after_near_miss_routes_to_permuter() {
    let world = built_world();
    log(&world, &falling(24));
    let held = claim(&world, &["--name", "_near"]);
    let near = object(&[("_near", TWO, None), ("_kept", ZERO, None)]);
    assert_eq!(verdict(&submit(&world, &held, &near)), "near");

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "stop");
    assert_eq!(run.json["next"], "permute", "{}", run.json);
    assert_eq!(run.json["best"]["distance"], 1, "{}", run.json);
    let saved = run.json["best"]["source"].as_str().expect("best source");
    assert_eq!(fs::read(saved).expect("saved source"), near);
}

#[test]
/// WORK-7.
fn work_7_stop_far_from_reference_escalates() {
    let world = built_world();
    let at = |distance: u64| json!({"unit": "compile.main", "name": "_near", "verdict": "different", "distance": distance});
    log(&world, &(50..75).map(at).collect::<Vec<_>>());
    let held = claim(&world, &["--name", "_near"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "stop");
    assert_eq!(run.json["next"], "escalate", "{}", run.json);
    assert_eq!(run.json["best"]["distance"], 50, "{}", run.json);
    assert_eq!(run.json["best"]["source"], Value::Null, "{}", run.json);
}

#[test]
/// WORK-8.
fn work_8_lead_raises_attempt_budget() {
    let world = built_world();
    log(&world, &falling(25));
    let held = claim(&world, &["--name", "_near", "--attempts", "30"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(
        held["budget"],
        json!({"attempts": 25, "limit": 30, "left": 5})
    );
    assert_eq!(verdict(&run), "exact");
}

#[test]
/// WORK-8.
fn work_8_lead_raises_stall_limit() {
    let world = built_world();
    let at = |distance: u64| json!({"unit": "compile.main", "name": "_near", "distance": distance});
    let mut lines = vec![at(5)];
    lines.extend([6; 8].map(at));
    log(&world, &lines);
    let held = claim(&world, &["--name", "_near", "--stall", "20"]);

    let run = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );

    assert_eq!(verdict(&run), "exact");
}

/// WORK-9: a submission that fixes the claimed function while another matched function
/// changes is `broke`, and `others` names what broke and what got fixed.
#[test]
fn work_9_submission_reports_functions_it_broke() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near"]);

    let broke = submit(
        &world,
        &held,
        &object(&[
            ("_near", ONE, None),
            ("_kept", ONE, None),
            ("_dup", ZERO, None),
        ]),
    );

    assert_eq!(verdict(&broke), "broke");
    assert_eq!(broke.json["claimed"], "exact");
    assert_eq!(broke.json["others"]["broken"], json!(["_kept"]));
    assert_eq!(broke.json["others"]["fixed"], json!(["_dup"]));
    assert_eq!(broke.json["others"]["broken_count"], 1);
    assert_eq!(broke.json["others"]["fixed_count"], 1);

    // The claim stays open, so the worker fixes the breakage and submits again.
    let clean = submit(
        &world,
        &held,
        &object(&[("_near", ONE, None), ("_kept", ZERO, None)]),
    );
    assert_eq!(verdict(&clean), "exact");
    assert_eq!(clean.json["others"]["broken_count"], 0);
}

/// WORK-9: a unit graded against a reference binary and its symbols reports `others` too.
#[test]
fn work_9_linked_unit_reports_functions_it_broke() {
    let world = linked_world(
        SPLAT_MAP,
        &mips_object(&[("_exact", RETURN, None), ("_off", SET_ONE, None)]),
    );
    let held = claim(&world, &["--name", "_off"]);

    let broke = submit(
        &world,
        &held,
        &mips_object(&[("_exact", SET_ONE, None), ("_off", SET_TWO, None)]),
    );

    assert_eq!(verdict(&broke), "broke");
    assert_eq!(broke.json["others"]["broken"], json!(["_exact"]));
    assert_eq!(broke.json["others"]["fixed_count"], 0);
}

/// WORK-9: the text output says `BROKE` and names the function.
#[test]
fn work_9_text_output_says_broke() {
    let world = built_world();
    let held = claim(&world, &["--name", "_near"]);
    let id = held["claim"].as_str().expect("claim id");
    fs::write(
        world.project().join("attempt.c"),
        object(&[("_near", ONE, None), ("_kept", TWO, None)]),
    )
    .expect("attempt");

    let output = world
        .command()
        .args(["submit", "--claim", id, "--source", "attempt.c"])
        .output()
        .expect("rbit runs");

    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("BROKE"), "{text}");
    assert!(text.contains("_kept"), "{text}");
}

/// A unit whose compiler "compiles" the bytes it finds at `lib/part.obj` in the stage, so
/// only a source staged there changes the object.
fn part_world() -> World {
    let world = unbuilt_part_world();
    succeeds(&world.rbit(&["build"]));
    world
}

/// `part_world` before its first build, so the step cache is empty.
fn unbuilt_part_world() -> World {
    let script: &[u8] = b"#!/bin/sh\ncp \"$(dirname \"$1\")/lib/part.obj\" \"$2\"\n";
    let world = World::with_compiler(script, None);
    world.edit(
        "reprobit.toml",
        &UNIT_PROJECT.replace(
            "inputs = [\"source/main.c\"]",
            "inputs = [\"source/main.c\", \"source/lib/part.obj\"]",
        ),
    );
    let project = world.project();
    fs::create_dir_all(project.join("lib")).expect("lib dir");
    fs::write(project.join("main.c"), b"unused").expect("main");
    fs::write(
        project.join("lib/part.obj"),
        object(&[("_near", TWO, None)]),
    )
    .expect("part");
    fs::write(
        project.join("reference/main.obj"),
        object(&[("_near", ONE, None)]),
    )
    .expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

fn submit_as(world: &World, claim: &Value, source: &[u8], tree: &[&str]) -> Run {
    let id = claim["claim"].as_str().expect("claim id");
    fs::write(world.project().join("attempt.c"), source).expect("attempt");
    let mut args = vec!["submit", "--claim", id, "--source", "attempt.c"];
    args.extend(tree);
    world.rbit(&args)
}

/// WORK-10: `--as` stages the source at a tree path in place of the file there.
#[test]
fn work_10_submission_compiles_at_tree_path() {
    let world = part_world();
    let held = claim(&world, &["--name", "_near"]);
    let fixed = object(&[("_near", ONE, None)]);

    // Without `--as` the source replaces main.c, which this compiler never reads.
    let plain = submit_as(&world, &held, &fixed, &[]);
    assert_ne!(verdict(&plain), "exact", "{}", plain.json);

    let placed = submit_as(&world, &held, &fixed, &["--as", "lib/part.obj"]);
    assert_eq!(
        verdict(&placed),
        "exact",
        "{} {}",
        placed.json,
        placed.stderr
    );

    let project = world.project();
    assert_eq!(
        fs::read(project.join("lib/part.obj")).expect("part"),
        object(&[("_near", TWO, None)])
    );
    assert_eq!(fs::read(project.join("main.c")).expect("main"), b"unused");
}

/// WORK-10: a path that leaves the project is a usage error and compiles nothing.
#[test]
fn work_10_path_outside_project_is_refused() {
    let world = part_world();
    let held = claim(&world, &["--name", "_near"]);
    let before = logged(&world);
    for bad in ["../escape.c", "/tmp/escape.c", "reference/main.obj"] {
        let run = submit_as(&world, &held, b"x", &["--as", bad]);
        assert_eq!(run.code, 2, "{bad}: {} {}", run.json, run.stderr);
    }
    assert_eq!(logged(&world), before);
}

/// WORK-10: the same bytes for another path are not a repeat.
#[test]
fn work_10_repeat_is_per_path() {
    let world = part_world();
    let held = claim(&world, &["--name", "_near"]);
    let source = object(&[("_near", TWO, None)]);
    submit_as(&world, &held, &source, &["--as", "lib/part.obj"]);
    let again = submit_as(&world, &held, &source, &["--as", "lib/part.obj"]);
    assert_eq!(verdict(&again), "repeat");
    let other = submit_as(&world, &held, &source, &[]);
    assert_ne!(verdict(&other), "repeat", "{}", other.json);
}

/// Every file below `dir` outside `.reprobit`, with its bytes.
fn files_below(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).expect("dir").flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == ".reprobit") {
            continue;
        }
        if path.is_dir() {
            files_below(&path, root, out);
        } else {
            let name = path.strip_prefix(root).expect("below root");
            out.push((name.display().to_string(), fs::read(&path).expect("file")));
        }
    }
}

/// The project's files outside the state directory, and the step cache's entries.
fn snapshot(world: &World) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let root = world.project();
    let mut files = Vec::new();
    files_below(&root, &root, &mut files);
    files.retain(|(name, _)| name != "attempt.c");
    files.sort();
    let mut cache: Vec<String> = fs::read_dir(root.join(".reprobit/cache"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    cache.sort();
    (files, cache)
}

/// WORK-11: scratch compiles leave the project's files, the step cache and the header scan
/// as they were: the next build restores every step from the cache.
#[test]
fn work_11_scratch_build_leaves_header_scan_alone() {
    // No build yet: any cache entry or file after the submissions is theirs.
    let world = unbuilt_part_world();
    let held = claim(&world, &["--name", "_near"]);
    let before = snapshot(&world);
    assert!(before.1.is_empty(), "a cache entry before any build");
    let scratch = object(&[("_near", ONE, None)]);
    submit_as(&world, &held, &scratch, &["--as", "lib/part.obj"]);
    submit_as(&world, &held, &scratch, &["--as", "lib/new.h"]);
    submit_as(&world, &held, &object(&[("_near", ZERO, None)]), &[]);
    assert_eq!(snapshot(&world), before);
    // The first build finds nothing a scratch compile left, and writes the real object.
    let build = world.rbit(&["build"]);
    assert_eq!(
        succeeds(&build)["steps"][0]["cached"],
        false,
        "{}",
        build.json
    );
    assert_eq!(
        fs::read(world.project().join(".reprobit/stage/build/obj/main.obj")).expect("object"),
        object(&[("_near", TWO, None)])
    );
    let again = world.rbit(&["build"]);
    assert_eq!(
        succeeds(&again)["steps"][0]["cached"],
        true,
        "{}",
        again.json
    );
}
