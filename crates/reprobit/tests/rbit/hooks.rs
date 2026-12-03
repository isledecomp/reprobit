//! The `[hooks]` table: add-ons that judge a project's matches. The objects
//! are built here and the add-on is a local script, so no compiler is needed.

use std::fs;

use serde_json::Value;

use super::score::{ONE, TWO, ZERO, mips_object_data, mips_object_with, object, unit_world};
use super::{Run, World, succeeds};

/// The project file of `world`.
fn project(world: &World) -> String {
    fs::read_to_string(world.project().join("reprobit.toml")).expect("project file")
}

/// Appends `[hooks]` with `verdict` to the project of a world that lists the add-on.
fn hook(world: &World, verdict: &str) {
    hook_key(world, "verdict", verdict);
}

/// Appends `[hooks]` with `key` set to the TOML `value`.
pub(super) fn hook_key(world: &World, key: &str, value: &str) {
    let text = project(world);
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\n{key} = {value}\n"),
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

/// ADDON-15: a `[hooks]` key no requirement defines is refused, naming it.
#[test]
fn addon_15_undefined_hook_key_is_refused() {
    let both = object(&[("_f", ZERO, None)]);
    let world = unit_world(&both, &both);
    let text = project(&world);
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nlink = [\"fake-addon\"]\n"),
    );

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(error(&run).contains("link"), "{}", error(&run));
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

/// The catalog add-on `mips-elf-verdict`, as the repository ships it.
const MIPS_ELF_VERDICT: &[u8] =
    include_bytes!("../../../../catalog/addons/mips-elf-verdict/init.lua");

/// `addiu a0, a0, 4` and `addiu a0, a0, 8` (little-endian); the immediate is the addend of an
/// `R_MIPS_LO16` relocation, which the engine masks.
const ADDIU_4: &[u8] = &[4, 0, 0x84, 0x24];
const ADDIU_8: &[u8] = &[8, 0, 0x84, 0x24];

/// A built world over MIPS objects, with `mips-elf-verdict` hooked when `with_hook` is set.
fn mips_world(reference: &[u8], built: &[u8], with_hook: bool) -> World {
    let world = unit_world(reference, built);
    world.addon(MIPS_ELF_VERDICT, "");
    if with_hook {
        hook(&world, "[\"fake-addon\"]");
    }
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

/// The `_f` and `_g` of a MIPS object, each with a LO16 relocation against `_data`.
fn lo16(f: &[u8], g: &[u8]) -> Vec<u8> {
    let target = Some(("_data", object::elf::R_MIPS_LO16));
    mips_object_with(&[("_f", f, target), ("_g", g, target)])
}

/// ADDON-18: a differing addend is demoted by the add-on, and graded `reloc` without it.
#[test]
fn addon_18_differing_addend_is_demoted() {
    let reference = lo16(ADDIU_4, ADDIU_4);
    let built = lo16(ADDIU_8, ADDIU_4);

    let plain = mips_world(&reference, &built, false).rbit(&["score"]);
    assert_eq!(row(&plain, "_f")["grade"], "reloc", "{}", plain.json);

    let run = mips_world(&reference, &built, true).rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_f")["grade"], "different", "{}", run.json);
    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert!(reason.contains("addend"), "{reason}");
}

/// ADDON-18: an equal addend is kept, so the add-on demotes only the function that differs.
#[test]
fn addon_18_equal_addend_is_kept() {
    let reference = lo16(ADDIU_4, ADDIU_4);
    let built = lo16(ADDIU_8, ADDIU_4);

    let run = mips_world(&reference, &built, true).rbit(&["score"]);

    assert_eq!(row(&run, "_g")["grade"], "exact", "{}", run.json);
    assert!(row(&run, "_g").get("hook").is_none(), "{}", run.json);

    let same = lo16(ADDIU_4, ADDIU_4);
    let clean = mips_world(&same, &same, true).rbit(&["score"]);
    assert_eq!(clean.code, 0, "{} {}", clean.json, clean.stderr);
    assert!(row(&clean, "_f").get("hook").is_none(), "{}", clean.json);
}

/// Two functions graded `different` that the engine ranks equal, `_p` before `_q`.
fn equal_pair() -> World {
    let reference = object(&[("_p", ONE, None), ("_q", ONE, None)]);
    let built = object(&[("_p", TWO, None), ("_q", TWO, None)]);
    let world = unit_world(&reference, &built);
    succeeds(&world.rbit(&["setup"]));
    world
}

fn listed(run: &Run) -> Vec<&str> {
    run.json["functions"]
        .as_array()
        .expect("functions")
        .iter()
        .map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

/// Hooks the add-on `script` into `world` as its score.
fn scored_by(world: &World, script: &str) {
    world.addon(script.as_bytes(), "");
    hook_key(world, "score", "\"fake-addon\"");
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
}

const B_IS_CLOSER: &str = r#"
function score(input)
  if input.symbol == "_p" then return 9 end
  return 1
end
"#;

/// ADDON-19: triage ranks equal functions by the add-on's score.
#[test]
fn addon_19_triage_ranks_by_score() {
    let world = equal_pair();
    succeeds(&world.rbit(&["build"]));
    let plain = world.rbit(&["triage"]);
    assert_eq!(listed(&plain), ["_p", "_q"], "{}", plain.json);

    scored_by(&world, B_IS_CLOSER);
    let run = world.rbit(&["triage"]);

    succeeds(&run);
    assert_eq!(listed(&run), ["_q", "_p"], "{}", run.json);
}

/// ADDON-19: a score of zero grades nothing.
#[test]
fn addon_19_zero_score_certifies_nothing() {
    let world = equal_pair();
    scored_by(&world, "function score(input) return 0 end");

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_p")["grade"], "different");
    assert_eq!(row(&run, "_p")["score"], 0);
    assert_eq!(run.json["different"], 2);
}

/// ADDON-19: a score that is no non-negative integer fails the run, naming the add-on.
#[test]
fn addon_19_bad_score_fails_run_naming_add_on() {
    for answer in ["-1", "\"far\"", "1.5", "nil"] {
        let world = equal_pair();
        scored_by(
            &world,
            &format!("function score(input) return {answer} end"),
        );

        let run = world.rbit(&["score"]);

        assert_ne!(run.code, 0, "{answer}: {} {}", run.json, run.stderr);
        assert!(error(&run).contains("fake-addon"), "{answer}: {}", run.json);
    }
}

/// ADDON-19: a score hook outside `toolchain.tools` is refused, naming the id.
#[test]
fn addon_19_score_hook_outside_toolchain_tools_is_refused() {
    let world = equal_pair();
    hook_key(&world, "score", "\"nope\"");

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(error(&run).contains("nope"), "{}", run.json);
}

/// `_f` of a MIPS object, with a LO16 relocation against its file-local data symbol `label`.
fn local_data(label: &str, bytes: &[u8]) -> Vec<u8> {
    let target = Some((label, object::elf::R_MIPS_LO16));
    mips_object_data(&[("_f", ADDIU_4, target)], &[(label, bytes)])
}

/// ADDON-18: the add-on demotes a match whose file-local data differs in its bytes, though the
/// compiler named the label differently.
#[test]
fn addon_18_differing_local_data_is_demoted() {
    let reference = local_data("$12", &[1, 2, 3, 4]);
    let built = local_data("$14", &[1, 2, 3, 5]);

    let plain = mips_world(&reference, &built, false).rbit(&["score"]);
    assert_eq!(row(&plain, "_f")["grade"], "reloc", "{}", plain.json);

    let run = mips_world(&reference, &built, true).rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_f")["grade"], "different", "{}", run.json);
    let reason = row(&run, "_f")["hook"].as_str().expect("a reason");
    assert!(reason.contains("data"), "{reason}");
}

/// ADDON-18: a file-local data symbol with the same bytes under another label is kept.
#[test]
fn addon_18_equal_local_data_is_kept() {
    let reference = local_data("$12", &[1, 2, 3, 4]);
    let built = local_data("$14", &[1, 2, 3, 4]);

    let run = mips_world(&reference, &built, true).rbit(&["score"]);

    assert_eq!(run.code, 0, "{} {}", run.json, run.stderr);
    assert_eq!(row(&run, "_f")["grade"], "reloc", "{}", run.json);
    assert!(row(&run, "_f").get("hook").is_none(), "{}", run.json);
}
