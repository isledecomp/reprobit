//! TRIAGE-1 to TRIAGE-4: `rbit triage` lists the functions worth a worker's time next,
//! cheapest first, each with its reason and the budget left.

use std::fs;

use serde_json::{Value, json};

use super::score::{LOAD, ONE, TWO, ZERO, object, unit_world};
use super::{Run, World, succeeds};

/// `_kept` matches, `_dup` is its missing twin, `_near` differs in an immediate, `_far` in
/// its instructions, and `_gone` is missing with no twin.
fn built_world() -> World {
    let world = unit_world(
        &object(&[
            ("_kept", ZERO, None),
            ("_dup", ZERO, None),
            ("_near", ONE, None),
            ("_far", TWO, None),
            ("_gone", LOAD, Some("_a")),
        ]),
        &object(&[
            ("_kept", ZERO, None),
            ("_near", TWO, None),
            ("_far", ZERO, None),
        ]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

fn listed(run: &Run) -> Vec<(String, String)> {
    run.json["functions"]
        .as_array()
        .unwrap_or_else(|| panic!("no functions: {} {}", run.json, run.stderr))
        .iter()
        .map(|item| {
            (
                item["name"].as_str().expect("name").to_owned(),
                item["reason"].as_str().expect("reason").to_owned(),
            )
        })
        .collect()
}

fn attempts(world: &World, counts: &[(&str, usize)]) {
    let dir = world.project().join(".reprobit/work");
    fs::create_dir_all(&dir).expect("work dir");
    let mut text = String::new();
    for (name, count) in counts {
        for _ in 0..*count {
            text.push_str(&json!({"unit": "compile.main", "name": name}).to_string());
            text.push('\n');
        }
    }
    fs::write(dir.join("attempts.jsonl"), text).expect("attempts");
}

#[test]
fn triage_1_lists_twins_then_near_misses_then_rest() {
    let world = built_world();

    let run = world.rbit(&["triage"]);

    succeeds(&run);
    assert_eq!(
        listed(&run),
        [
            ("_dup", "twin"),
            ("_near", "near"),
            ("_far", "different"),
            ("_gone", "missing"),
        ]
        .map(|(name, reason)| (name.to_owned(), reason.to_owned()))
    );
    assert_eq!(run.json["functions"][0]["twin"]["name"], "_kept");
    assert_eq!(run.json["functions"][0]["unit"], "compile.main");
}

#[test]
/// TRIAGE-2.
fn triage_2_each_function_carries_budget_left() {
    let world = built_world();
    attempts(&world, &[("_near", 3), ("_far", 25)]);

    let run = world.rbit(&["triage"]);

    succeeds(&run);
    let near = run.json["functions"]
        .as_array()
        .expect("functions")
        .iter()
        .find(|item| item["name"] == "_near")
        .expect("_near listed");
    assert_eq!(
        near["budget"],
        json!({"attempts": 3, "limit": 25, "left": 22})
    );
    assert!(listed(&run).iter().all(|(name, _)| name != "_far"));
    assert_eq!(run.json["stopped"], 1);
}

#[test]
/// TRIAGE-3.
fn triage_3_writes_no_record_of_matches() {
    let world = built_world();

    succeeds(&world.rbit(&["triage"]));

    assert!(!world.project().join("reprobit.matched").exists());
}

#[test]
fn triage_4_limit_shortens_list_but_not_total() {
    let world = built_world();

    let run = world.rbit(&["triage", "--limit", "2"]);

    succeeds(&run);
    assert_eq!(listed(&run).len(), 2);
    assert_eq!(run.json["total"], Value::from(4));
}
