//! `rbit variants`: an add-on proposes whole-source rewrites and the engine compiles
//! each through the step's compiler. The fake compiler picks an object from marker
//! words in the source it gets, so a rewrite that adds `GOOD` matches the reference.

use std::fs;

use serde_json::{Value, json};

use super::rewrite::{SAVES_EDI_FIRST, SAVES_ESI_FIRST, coff_function};
use super::{Run, World, succeeds};

/// Exits 1 on `BROKEN`; else copies `good.o` for `GOOD`, `near.o` for `NEAR`, `bad.o` otherwise.
pub(crate) const PICKS: &[u8] = b"#!/bin/sh\nwhile [ $# -gt 2 ]; do shift; done\nd=${1%/*}\ngrep -q BROKEN \"$1\" && exit 1\nif grep -q GOOD \"$1\"; then cp \"$d/good.o\" \"$2\"; elif grep -q NEAR \"$1\"; then cp \"$d/near.o\" \"$2\"; else cp \"$d/bad.o\" \"$2\"; fi\n";

/// `SAVES_EDI_FIRST` adding 2 instead of 1: one immediate away from the reference.
fn adds_two() -> Vec<u8> {
    let mut code = SAVES_EDI_FIRST.to_vec();
    code[10] = 0x02;
    code
}

/// A project compiling `main.c`, holding `base`, against a reference holding `SAVES_EDI_FIRST`,
/// with the add-on `script` listed under `[hooks] variants` unless `hooked` is false.
pub(crate) fn variants_world(base: &str, script: &str, hooked: bool) -> World {
    variants_world_with(PICKS, base, script.as_bytes(), hooked)
}

/// `variants_world` over the fake `compiler` and an add-on given as bytes.
pub(crate) fn variants_world_with(
    compiler: &[u8],
    base: &str,
    script: &[u8],
    hooked: bool,
) -> World {
    let world = World::with_compiler(compiler, None);
    world.addon(script, "");
    let hooks = if hooked {
        "\n[hooks]\nvariants = [\"fake-addon\"]\n"
    } else {
        ""
    };
    world.edit(
        "reprobit.toml",
        &format!(
            "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\ntools = [\"fake-addon\"]\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [\"${{SOURCE}}/main.c\", \"main.obj\"]\ninputs = [\"source/main.c\", \"source/good.o\", \"source/near.o\", \"source/bad.o\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n{hooks}"
        ),
    );
    let project = world.project();
    fs::write(project.join("main.c"), base).expect("main.c");
    fs::write(project.join("good.o"), coff_function(SAVES_EDI_FIRST)).expect("good.o");
    fs::write(project.join("near.o"), coff_function(&adds_two())).expect("near.o");
    fs::write(project.join("bad.o"), coff_function(SAVES_ESI_FIRST)).expect("bad.o");
    fs::write(
        project.join("reference/main.obj"),
        coff_function(SAVES_EDI_FIRST),
    )
    .expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

pub(crate) fn search(world: &World, extra: &[&str]) -> Run {
    let base = ["variants", "--step", "compile.main", "--symbol", "_f"];
    world.rbit(&[&base[..], extra].concat())
}

/// The names of the trials, the base being `null`.
pub(crate) fn trial_names(run: &Run) -> Vec<Value> {
    run.json["trials"]
        .as_array()
        .expect("trials")
        .iter()
        .map(|trial| trial["name"].clone())
        .collect()
}

const PLAIN_THEN_WINNER: &str = r#"
function variants(source, symbol)
  return {
    { name = "plain", source = "other\n" },
    { name = "winner", source = "GOOD\n" },
  }
end
"#;

/// SEARCH-1: a variants hook naming an add-on that `toolchain.tools` omits is refused.
#[test]
fn search_1_unlisted_hook_add_on_is_refused() {
    let world = variants_world("base\n", PLAIN_THEN_WINNER, true);
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");
    world.edit(
        "reprobit.toml",
        &text.replace("tools = [\"fake-addon\"]\n", ""),
    );

    let run = search(&world, &[]);

    assert_ne!(run.code, 0, "{}", run.json);
    let error = run.json["error"].as_str().expect("an error");
    assert!(error.contains("hooks.variants"), "{error}");
    assert!(error.contains("fake-addon"), "{error}");
}

/// SEARCH-1: without a variants hook the command says which table to fill.
#[test]
fn search_1_missing_hook_is_usage_error() {
    let world = variants_world("base\n", PLAIN_THEN_WINNER, false);

    let run = search(&world, &[]);

    assert_ne!(run.code, 0, "{}", run.json);
    assert!(
        run.json["error"]
            .as_str()
            .expect("an error")
            .contains("hooks.variants"),
        "{}",
        run.json
    );
}

/// SEARCH-2: the first variant that compiles to the reference is found and written out,
/// and the project's own source stays as it was.
#[test]
fn search_2_matching_variant_is_found_and_source_is_untouched() {
    let world = variants_world("base\n", PLAIN_THEN_WINNER, true);

    let run = search(&world, &[]);

    let report = succeeds(&run);
    assert_eq!(report["found"]["name"], "winner", "{report}");
    assert_eq!(report["tried"], 3, "{report}");
    let path = report["found"]["path"]
        .as_str()
        .expect("the written source");
    assert_eq!(fs::read_to_string(path).expect("variant"), "GOOD\n");
    assert_eq!(
        fs::read_to_string(world.project().join("main.c")).expect("main.c"),
        "base\n"
    );
}

/// SEARCH-2: a script's own claim that a variant matches is never read.
#[test]
fn search_2_claimed_match_is_not_believed() {
    let world = variants_world(
        "base\n",
        r#"function variants(source, symbol)
             return { { name = "liar", source = "other\n", matches = true, equivalent = true } }
           end"#,
        true,
    );

    let run = search(&world, &[]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(run.json["found"], Value::Null, "{}", run.json);
    assert_eq!(run.json["tried"], 2, "{}", run.json);
}

/// SEARCH-3: variants run in the add-on's order, a repeat of the base is not compiled,
/// and the search ends at the first match.
#[test]
fn search_3_order_is_kept_repeats_skipped_and_first_match_wins() {
    let world = variants_world(
        "base\n",
        r#"function variants(source, symbol)
             return {
               { name = "first", source = "other\n" },
               { name = "repeat-of-base", source = source },
               { name = "second", source = "GOOD one\n" },
               { name = "third", source = "GOOD two\n" },
             }
           end"#,
        true,
    );

    let run = search(&world, &[]);

    let report = succeeds(&run);
    assert_eq!(
        trial_names(&run),
        [json!(null), json!("first"), json!("second")],
        "{report}"
    );
    assert_eq!(report["found"]["name"], "second", "{report}");
}

const TWO_STEPS: &str = r#"
function variants(source, symbol)
  if source:find("NEAR", 1, true) then
    return { { name = "finish", source = "GOOD\n" } }
  end
  return { { name = "step", source = "NEAR\n" }, { name = "noise", source = "other\n" } }
end
"#;

/// SEARCH-4: the nearest variant seeds the next round, so a win of two spellings is found.
#[test]
fn search_4_nearest_variant_seeds_next_round() {
    let world = variants_world("base\n", TWO_STEPS, true);

    let run = search(&world, &[]);

    let report = succeeds(&run);
    assert_eq!(report["found"]["name"], "finish", "{report}");
    assert_eq!(
        trial_names(&run),
        [json!(null), json!("step"), json!("noise"), json!("finish")],
        "{report}"
    );
}

/// SEARCH-4: one round does not reach a win that needs two.
#[test]
fn search_4_one_round_ends_exhausted() {
    let world = variants_world("base\n", TWO_STEPS, true);

    let run = search(&world, &["--rounds", "1"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(run.json["stop"], "exhausted", "{}", run.json);
}

/// SEARCH-5: the compile budget stops the search with a typed stop.
#[test]
fn search_5_budget_stops_search() {
    let world = variants_world(
        "base\n",
        r#"function variants(source, symbol)
             return { { name = "a", source = "a\n" }, { name = "b", source = "b\n" }, { name = "c", source = "c\n" } }
           end"#,
        true,
    );

    let run = search(&world, &["--limit", "2"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(run.json["tried"], 3, "{}", run.json);
    assert_eq!(run.json["stop"], "budget", "{}", run.json);
}

/// SEARCH-5: a variant the compiler rejects is a trial with an error, and the search goes on.
#[test]
fn search_5_rejected_variant_is_trial_with_error() {
    let world = variants_world(
        "base\n",
        r#"function variants(source, symbol)
             return { { name = "broken", source = "BROKEN\n" }, { name = "winner", source = "GOOD\n" } }
           end"#,
        true,
    );

    let run = search(&world, &[]);

    let report = succeeds(&run);
    assert!(report["trials"][1]["error"].is_string(), "{report}");
    assert_eq!(report["found"]["name"], "winner", "{report}");
}
