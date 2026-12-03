//! The `[hooks]` table: add-ons that judge a project's matches. The objects
//! are built here and the add-on is a local script, so no compiler is needed.

use std::fs;

use serde_json::Value;

use super::score::{ONE, TWO, ZERO, object, unit_world};
use super::{Run, World, succeeds};

/// The project file of `world`.
fn project(world: &World) -> String {
    fs::read_to_string(world.project().join("reprobit.toml")).expect("project file")
}

/// Appends `[hooks]` with `verdict` to the project of a world that lists the add-on.
fn hook(world: &World, verdict: &str) {
    let text = project(world);
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nverdict = {verdict}\n"),
    );
}

/// A built world whose `_f` and `_g` are identical to their reference, with the add-on `script`
/// hooked as a verdict.
fn hooked(script: &str) -> World {
    let both = object(&[("_f", ZERO, None), ("_g", ONE, None)]);
    let world = unit_world(&both, &both);
    world.addon(script.as_bytes(), "");
    hook(&world, "[\"fake-addon\"]");
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

/// A built world whose `_f` differs from its reference, with `script` hooked as a verdict.
fn differing(script: &str) -> World {
    let world = unit_world(&object(&[("_f", ONE, None)]), &object(&[("_f", TWO, None)]));
    world.addon(script.as_bytes(), "");
    hook(&world, "[\"fake-addon\"]");
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

fn row<'a>(run: &'a Run, name: &str) -> &'a Value {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .find(|item| item["name"] == name)
        .expect("the symbol is graded")
}

fn error(run: &Run) -> &str {
    run.json["error"].as_str().expect("an error")
}

const REJECT_F: &str = r#"
function verdict(input)
  if input.symbol == "_f" and input.grade == "exact" then return "addend differs" end
end
"#;

/// ADDON-16: a reason from the hook demotes an exact function and fails the run.
#[test]
fn addon_16_verdict_reason_demotes_exact_function() {
    let world = hooked(REJECT_F);

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_f")["grade"], "different");
    assert_eq!(row(&run, "_f")["hook"], "addend differs");
    assert_eq!(row(&run, "_g")["grade"], "exact");
    assert!(row(&run, "_g").get("hook").is_none());
    assert_eq!(run.json["different"], 1);
}

/// ADDON-16: a demoted function that the record held as matched is a regression.
#[test]
fn addon_16_demoted_recorded_match_is_regression() {
    let world = hooked(REJECT_F);
    let hooked_toml = project(&world);
    let hooks_at = hooked_toml.find("\n[hooks]").expect("hooks table");
    world.edit("reprobit.toml", &hooked_toml[..hooks_at]);
    succeeds(&world.rbit(&["score"]));
    world.edit("reprobit.toml", &hooked_toml);

    let run = world.rbit(&["score", "--regressions"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_f")["regressed"], true);
}

/// ADDON-16: the hook is never called for a function that does not match.
#[test]
fn addon_16_hook_is_not_called_for_different_function() {
    let world = differing(
        r#"function verdict(input)
             if input.grade == "exact" or input.grade == "reloc" then return nil end
             error("called for " .. input.grade)
           end"#,
    );

    let run = world.rbit(&["score"]);

    assert_eq!(
        run.code, 1,
        "different fails the run, not the hook: {}",
        run.stderr
    );
    assert_eq!(row(&run, "_f")["grade"], "different");
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
}

/// ADDON-16: whatever a hook returns, a different function stays different.
#[test]
fn addon_16_hook_cannot_promote_different_function() {
    let world = differing(r#"function verdict(input) return "exact" end"#);

    let run = world.rbit(&["score"]);

    assert_eq!(row(&run, "_f")["grade"], "different");
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
    assert_eq!(run.json["matched_percent"], 0.0);
}

/// ADDON-15: a hook id outside `toolchain.tools` is refused by name.
#[test]
fn addon_15_hook_outside_toolchain_tools_is_refused() {
    let both = object(&[("_f", ZERO, None)]);
    let world = unit_world(&both, &both);
    hook(&world, "[\"nope\"]");

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("nope") && error(&run).contains("toolchain.tools"),
        "{}",
        error(&run)
    );
}

/// ADDON-15: a hook id that is not an add-on is refused by name.
#[test]
fn addon_15_hook_that_is_not_add_on_is_refused() {
    let both = object(&[("_f", ZERO, None)]);
    let world = unit_world(&both, &both);
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog");
    fs::write(
        &catalog,
        format!("{text}\n{}", text.replace("fake-cc", "other-cc")),
    )
    .expect("catalog");
    let text = project(&world);
    world.edit(
        "reprobit.toml",
        &text.replace(
            "compiler = \"fake-cc\"",
            "compiler = \"fake-cc\"\ntools = [\"other-cc\"]",
        ),
    );
    hook(&world, "[\"other-cc\"]");
    succeeds(&world.rbit(&["setup"]));

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("other-cc") && error(&run).contains("not an add-on"),
        "{}",
        error(&run)
    );
}

/// ADDON-15: `score`, `source` and `symbols` are not defined yet.
#[test]
fn addon_15_undefined_hook_key_is_refused() {
    let both = object(&[("_f", ZERO, None)]);
    let world = unit_world(&both, &both);
    let text = project(&world);
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nscore = \"fake-addon\"\n"),
    );

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
}

/// ADDON-16: a hook that errors fails the run, naming the add-on.
#[test]
fn addon_16_hook_error_fails_run_naming_add_on() {
    let world = hooked(r#"function verdict(input) error("boom") end"#);

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("fake-addon") && error(&run).contains("boom"),
        "{}",
        error(&run)
    );
}

/// ADDON-16: a hook that never ends fails the run rather than passing.
#[test]
fn addon_16_hook_limit_stop_fails_run_naming_add_on() {
    let world = hooked("function verdict(input) local n = 0 while true do n = n + 1 end end");

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("fake-addon") && error(&run).contains("limit"),
        "{}",
        error(&run)
    );
}

/// ADDON-16: `rbit verify` grades through the same hooks, so a demoted function is not verified.
#[test]
fn addon_16_verify_does_not_certify_demoted_function() {
    let world = hooked(REJECT_F);
    let text = project(&world);
    world.edit(
        "reprobit.toml",
        &text.replace(
            "\n[hooks]",
            "\n[[target]]\nid = \"main\"\nartifact = \"obj/main.obj\"\nreference = \"reference/main.obj\"\n\n[hooks]",
        ),
    );

    let run = world.rbit(&["verify"]);

    assert_eq!(
        run.json["progress"]["functions"], 2,
        "{} {}",
        run.json, run.stderr
    );
    assert_eq!(
        run.json["progress"]["verified"], 1,
        "{} {}",
        run.json, run.stderr
    );
}
