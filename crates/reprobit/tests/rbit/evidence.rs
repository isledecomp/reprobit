//! EVIDENCE-1 to EVIDENCE-3: `rbit verify` records each verified function's proof, progress
//! counts only the bytes it verified, and an equivalent function is reported apart.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::score::{LOAD, ONE, TWO, ZERO, object};
use super::{World, succeeds};

/// A step building `_f` as `ONE`, `_g` as `g` and `_h` loading `_b`, against a reference
/// object of `ONE`, `ZERO` and `_h` loading `_a`. The target's reference is the built
/// object itself when `linked_matches`, else the reference object.
fn evidence_world(g: &[u8], linked_matches: bool) -> World {
    evidence_world_for(g, ZERO, linked_matches)
}

/// [`evidence_world`] with `reference_g` as the reference object's `_g`.
fn evidence_world_for(g: &[u8], reference_g: &[u8], linked_matches: bool) -> World {
    let world = World::new();
    world.edit(
        "reprobit.toml",
        "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.c\", \"main.obj\"]\ninputs = [\"source/main.c\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n\n[[target]]\nid = \"app\"\nartifact = \"main.obj\"\nreference = \"reference/app.obj\"\n",
    );
    let project = world.project();
    let built = object(&[("_f", ONE, None), ("_g", g, None), ("_h", LOAD, Some("_b"))]);
    let reference = object(&[
        ("_f", ONE, None),
        ("_g", reference_g, None),
        ("_h", LOAD, Some("_a")),
    ]);
    fs::write(project.join("main.c"), &built).expect("main.c");
    fs::write(project.join("reference/main.obj"), &reference).expect("reference object");
    let linked = if linked_matches { &built } else { &reference };
    fs::write(project.join("reference/app.obj"), linked).expect("target reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

/// EVIDENCE-1: only the exact function is recorded, with its proof.
#[test]
fn evidence_1_each_verified_function_records_its_proof() {
    let world = evidence_world(TWO, false);

    let run = world.rbit(&["verify"]);

    assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
    let report = &run.json;
    assert!(report["rbit"].is_string(), "{report}");
    assert_eq!(report["compiler"]["id"], "fake-cc", "{report}");
    assert!(report["tools"].is_array(), "{report}");
    let matches: Value = serde_json::from_slice(
        &fs::read(Path::new(report["matches"].as_str().expect("matches path")))
            .expect("matches.json"),
    )
    .expect("matches json");
    assert_eq!(
        matches,
        json!([{
            "unit": "compile.main",
            "name": "_f",
            "grade": "exact",
            "size": 6,
            "sha256": hex::encode(Sha256::digest(ONE)),
            "args": ["${SOURCE}/main.c", "main.obj"],
        }])
    );
}

/// EVIDENCE-2: a different and a reloc function count toward the total, not the progress.
#[test]
fn evidence_2_progress_counts_only_verified_bytes() {
    let world = evidence_world(TWO, false);

    let run = world.rbit(&["verify"]);
    let status = world.rbit(&["status"]);

    let progress = json!({
        "functions": 3, "verified": 1, "bytes": 15, "verified_bytes": 6,
        "equivalent": 0, "equivalent_bytes": 0,
    });
    assert_eq!(run.json["progress"], progress, "{}", run.json);
    assert_eq!(status.json["progress"], progress, "{}", status.json);
}

/// EVIDENCE-2: a build and a score alone verify nothing.
#[test]
fn evidence_2_no_progress_before_a_verification() {
    let world = evidence_world(ZERO, true);
    succeeds(&world.rbit(&["build"]));
    succeeds(&world.rbit(&["score"]));

    let status = world.rbit(&["status"]);

    assert_eq!(status.json["progress"], Value::Null, "{}", status.json);
}

/// EVIDENCE-2: a reloc function counts once every target is identical.
#[test]
fn evidence_2_an_identical_target_verifies_its_reloc_functions() {
    let world = evidence_world(ZERO, true);

    let run = world.rbit(&["verify"]);

    let report = succeeds(&run);
    assert_eq!(
        report["progress"],
        json!({
            "functions": 3, "verified": 3, "bytes": 15, "verified_bytes": 15,
            "equivalent": 0, "equivalent_bytes": 0,
        }),
        "{report}"
    );
}

/// The catalog's `msvc-4x` script, whose catalog entry sets `equivalent`; the host proves
/// equivalence, so the script's text does not matter to the verdict.
const ADDON: &[u8] = include_bytes!("../../../../catalog/addons/msvc-4x/init.lua");

/// `xor eax, eax; ret` as the reference encodes the xor, `33 c0` where `ZERO` has `31 c0`.
const ZERO_OTHER_ENCODING: &[u8] = &[0x33, 0xc0, 0xc3];

/// EVIDENCE-3: only the different function is asked about, and it counts apart.
#[test]
fn evidence_3_an_equivalent_function_is_reported_apart() {
    let world = evidence_world_for(ZERO, ZERO_OTHER_ENCODING, false);
    world.addon(ADDON, "equivalent = true\n");
    succeeds(&world.rbit(&["setup"]));

    let run = world.rbit(&["verify"]);

    assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
    let report = &run.json;
    assert_eq!(
        report["equivalent"],
        json!([{ "unit": "compile.main", "name": "_g", "size": 3, "addon": "fake-addon" }]),
        "{report}"
    );
    assert_eq!(
        report["progress"],
        json!({
            "functions": 3, "verified": 1, "bytes": 15, "verified_bytes": 6,
            "equivalent": 1, "equivalent_bytes": 3,
        }),
        "{report}"
    );
    let matches: Value = serde_json::from_slice(
        &fs::read(Path::new(report["matches"].as_str().expect("matches path")))
            .expect("matches.json"),
    )
    .expect("matches json");
    let names: Vec<&Value> = matches
        .as_array()
        .expect("list")
        .iter()
        .map(|item| &item["name"])
        .collect();
    assert_eq!(names, [&json!("_f")], "{matches}");
}

/// EVIDENCE-3: a function the checker does not prove stays different, whatever the script says.
#[test]
fn evidence_3_a_function_the_checker_does_not_prove_is_not_reported_equivalent() {
    let world = evidence_world(TWO, false);
    world.addon(ADDON, "equivalent = true\n");
    succeeds(&world.rbit(&["setup"]));

    let run = world.rbit(&["verify"]);

    assert_eq!(run.json["equivalent"], json!([]), "{}", run.json);
    assert_eq!(run.json["progress"]["equivalent"], 0, "{}", run.json);
}

/// EVIDENCE-3: an add-on whose entry does not set `equivalent` is not asked.
#[test]
fn evidence_3_an_add_on_without_the_flag_is_not_asked() {
    let world = evidence_world_for(ZERO, ZERO_OTHER_ENCODING, false);
    world.addon(ADDON, "");
    succeeds(&world.rbit(&["setup"]));

    let run = world.rbit(&["verify"]);

    assert_eq!(run.json["equivalent"], json!([]), "{}", run.json);
    assert_eq!(run.json["progress"]["equivalent"], 0, "{}", run.json);
}

/// Every `init.lua` under `world`'s home, which holds the installed add-on's.
fn installed_scripts(world: &World) -> Vec<std::path::PathBuf> {
    let mut pending = vec![world.home()];
    let mut found = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).expect("reads the home").flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "init.lua") {
                found.push(path);
            }
        }
    }
    assert!(!found.is_empty(), "no installed init.lua");
    found
}

/// ADDON-1, EVIDENCE-3: an installed script that no longer matches its pin fails a
/// verification that would otherwise pass.
#[test]
fn evidence_3_a_changed_add_on_script_fails_the_verification() {
    let world = evidence_world(TWO, true);
    world.addon(ADDON, "equivalent = true\n");
    succeeds(&world.rbit(&["setup"]));
    for script in installed_scripts(&world) {
        fs::write(script, b"function propose() return {} end\n").expect("edits");
    }

    let run = world.rbit(&["verify"]);

    assert_ne!(run.code, 0, "{}\n{}", run.json, run.stderr);
    assert!(run.stderr.contains("pins"), "{}\n{}", run.json, run.stderr);
}
