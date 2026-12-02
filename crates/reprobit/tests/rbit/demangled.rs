//! DEMANGLE-6: `scan`, `triage`, `claim` and `locate` show a mangled symbol's demangled name
//! beside its raw name, only when the two differ.

use std::fs;

use serde_json::Value;

use super::locate::archive;
use super::score::{ONE, TWO, ZERO, object, unit_world};
use super::{World, succeeds};

const RAVEN: &str = "Execute__5RavenFv";
const SHOWN: &str = "Raven::Execute(void)";

/// What `rbit <args>` prints without `--json`.
fn human(world: &World, args: &[&str]) -> String {
    let output = world.command().args(args).output().expect("rbit runs");
    assert!(output.status.success(), "rbit {args:?} failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The item of `list` whose `name` is `name`.
fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .expect("a list")
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("{name} in {list}"))
}

/// A built project whose one unit holds a mangled and a plain function, both off by an
/// immediate, so triage lists both.
fn built_world() -> World {
    let world = unit_world(
        &object(&[(RAVEN, ONE, None), ("_plain", ONE, None)]),
        &object(&[(RAVEN, TWO, None), ("_plain", TWO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

#[test]
fn demangle_6_scan_shows_the_demangled_name_of_a_mangled_symbol() {
    let world = World::new();
    fs::write(
        world.project().join("target.obj"),
        object(&[(RAVEN, ZERO, None), ("_plain", ZERO, None)]),
    )
    .expect("target");

    let run = world.rbit(&["scan", "target.obj"]);

    let symbols = &succeeds(&run)["symbols"];
    assert_eq!(named(symbols, RAVEN)["demangled"], SHOWN);
    assert!(named(symbols, "_plain").get("demangled").is_none());
    let text = human(&world, &["scan", "target.obj"]);
    assert!(text.contains(&format!("{RAVEN} ({SHOWN})")), "{text}");
    assert!(!text.contains("_plain ("), "{text}");
}

#[test]
fn demangle_6_triage_shows_the_demangled_name_of_a_mangled_function() {
    let world = built_world();

    let run = world.rbit(&["triage"]);

    let functions = &succeeds(&run)["functions"];
    assert_eq!(named(functions, RAVEN)["demangled"], SHOWN);
    assert!(named(functions, "_plain").get("demangled").is_none());
    let text = human(&world, &["triage"]);
    assert!(text.contains(&format!("{RAVEN} ({SHOWN})")), "{text}");
}

#[test]
fn demangle_6_claim_shows_the_demangled_name_of_the_claimed_function() {
    let world = built_world();

    let run = world.rbit(&["claim", "--name", RAVEN]);

    assert_eq!(succeeds(&run)["demangled"], SHOWN);
    let plain = world.rbit(&["claim", "--name", "_plain"]);
    assert_eq!(succeeds(&plain)["demangled"], Value::Null);
    // A held function cannot be claimed again, so the text comes from a fresh project.
    let text = human(&built_world(), &["claim", "--name", RAVEN]);
    assert!(text.contains(&format!("{RAVEN} ({SHOWN})")), "{text}");
}

#[test]
fn demangle_6_locate_shows_the_demangled_name_of_a_placed_function() {
    let world = World::new();
    let code = [ZERO, &[0xcc], ZERO].concat();
    fs::write(
        world.project().join("image.obj"),
        object(&[("_image", &code, None)]),
    )
    .expect("image");
    let library = archive(&[(
        "a.obj",
        object(&[(RAVEN, ZERO, None), ("_plain", ZERO, None)]),
    )]);
    fs::write(world.project().join("sdk.a"), library).expect("library");

    let run = world.rbit(&["locate", "image.obj", "sdk.a"]);

    let functions = &succeeds(&run)["members"][0]["functions"];
    assert_eq!(named(functions, RAVEN)["demangled"], SHOWN);
    assert!(named(functions, "_plain").get("demangled").is_none());
    let text = human(&world, &["locate", "image.obj", "sdk.a"]);
    assert!(text.contains(&format!("{RAVEN} ({SHOWN})")), "{text}");
}
