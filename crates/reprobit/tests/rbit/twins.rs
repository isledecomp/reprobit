//! SCORE-12: a function that does not match names a matched twin, a function
//! whose reference has the same instructions, so its source can be copied.

use std::fs;

use serde_json::Value;

use super::score::{LOAD, ONE, TWO, ZERO, object, unit_world};
use super::{Run, World, succeeds};

fn entry<'run>(run: &'run Run, name: &str) -> &'run Value {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not graded: {}", run.json))
}

#[test]
fn score_12_a_function_names_its_matched_twin() {
    let world = World::new();
    let reference = object(&[
        ("_done", LOAD, Some("_a")),
        ("_copy", LOAD, Some("_b")),
        ("_one", ONE, None),
        ("_two", TWO, None),
    ]);
    let built = object(&[("_done", LOAD, Some("_a")), ("_one", ONE, None)]);
    fs::write(world.project().join("reference.obj"), reference).expect("reference");
    fs::write(world.project().join("built.obj"), built).expect("built");

    let run = world.rbit(&["score", "reference.obj", "built.obj"]);

    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(entry(&run, "_copy")["grade"], "missing");
    assert_eq!(entry(&run, "_copy")["twin"]["name"], "_done");
    assert_eq!(entry(&run, "_two")["twin"], Value::Null);
    assert_eq!(entry(&run, "_done")["twin"], Value::Null);
}

#[test]
fn score_12_a_project_twin_names_its_unit() {
    let world = unit_world(
        &object(&[("_kept", ZERO, None), ("_dup", ZERO, None)]),
        &object(&[("_kept", ZERO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{}", run.stderr);
    let twin = &entry(&run, "_dup")["twin"];
    assert_eq!(
        (&twin["unit"], &twin["name"]),
        (&"compile.main".into(), &"_kept".into())
    );
}
