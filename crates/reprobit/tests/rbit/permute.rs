//! `rbit permute`: decomp-permuter behind a near-miss gate. The fake permuter
//! compiles `base.c` through the `compile.sh` rbit writes until it is stopped,
//! or, with `PERMUTER_WINS` set, writes that file as a zero-score output after
//! two compiles. With `PERMUTER_LATE` set it first starts a background job that
//! appends to `late` in its directory for ten seconds.

use std::fmt::Write as _;
use std::fs;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::rewrite::{SAVES_EDI_FIRST, SAVES_ESI_FIRST, coff_function};
use super::{Run, World, succeeds};

const PERMUTER: &[u8] = b"#!/bin/sh\nd=$1\nn=0\nif [ -n \"$PERMUTER_LATE\" ]; then\n  (i=0; while [ $i -lt 100 ]; do printf . >> \"$d/late\"; sleep 0.1; i=$((i+1)); done) &\nfi\nwhile :; do\n  n=$((n+1))\n  sh \"$d/compile.sh\" \"$d/base.c\" -o \"$d/candidate.o\" || exit 3\n  if [ -n \"$PERMUTER_WINS\" ] && [ $n -ge 2 ]; then\n    mkdir \"$d/output-0-1\" && cp \"$PERMUTER_WINS\" \"$d/output-0-1/source.c\" && echo 0 > \"$d/output-0-1/score.txt\"\n    exit 0\n  fi\n  sleep 0.05\ndone\n";

/// `xor eax, eax; ret`: nothing like the reference.
const RETURNS_ZERO: &[u8] = &[0x31, 0xc0, 0xc3];

/// `SAVES_EDI_FIRST` adding 2 instead of 1: one immediate away from it.
fn adds_two() -> Vec<u8> {
    let mut code = SAVES_EDI_FIRST.to_vec();
    code[10] = 0x02;
    code
}

/// A project whose step compiles `main.c`, holding `source`, against a reference
/// holding `SAVES_EDI_FIRST`, with the fake permuter in the catalog.
fn permute_world(source: &[u8]) -> World {
    permute_world_of(&coff_function(SAVES_EDI_FIRST), &coff_function(source))
}

/// Like [`permute_world`], with the reference object and the source given whole.
pub(crate) fn permute_world_of(reference: &[u8], source: &[u8]) -> World {
    let world = World::new();
    let mirror = world.temp.path().join("mirror/permuter.py");
    fs::write(&mirror, PERMUTER).expect("permuter");
    let catalog = world.temp.path().join("catalog.toml");
    let mut text = fs::read_to_string(&catalog).expect("catalog");
    write!(
        text,
        "\n[tools.\"decomp-permuter\"]\nsummary = \"Fake permuter\"\nversion = \"1\"\nruns = \"host\"\nbin = {{ permuter = \"permuter.py\" }}\n\
         [[tools.\"decomp-permuter\".get]]\nurl = {url:?}\nsha256 = \"{pin}\"\nas = \"permuter.py\"\n",
        url = mirror.display().to_string(),
        pin = hex::encode(Sha256::digest(PERMUTER)),
    )
    .expect("catalog text");
    fs::write(&catalog, text).expect("catalog");
    world.edit(
        "reprobit.toml",
        "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.c\", \"main.obj\"]\ninputs = [\"source/main.c\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n",
    );
    let project = world.project();
    fs::write(project.join("main.c"), source).expect("main.c");
    fs::write(project.join("reference/main.obj"), reference).expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

/// Runs `rbit permute` on `_f` with `extra` arguments, the permuter writing `wins` if given.
fn permute(world: &World, wins: Option<&[u8]>, extra: &[&str]) -> Run {
    permute_symbol(world, "_f", wins, extra)
}

/// Like [`permute`], on `symbol`.
pub(crate) fn permute_symbol(
    world: &World,
    symbol: &str,
    wins: Option<&[u8]>,
    extra: &[&str],
) -> Run {
    let base = ["permute", "--step", "compile.main", "--symbol", symbol];
    let args = [&base[..], extra].concat();
    match wins {
        Some(code) => {
            let path = world.temp.path().join("wins.c");
            fs::write(&path, coff_function(code)).expect("winning source");
            world.rbit_env(&[("PERMUTER_WINS", path.to_str().expect("path"))], &args)
        }
        None => world.rbit(&args),
    }
}

/// Asserts `run` ended without a match for `stop`.
fn stopped<'a>(run: &'a Run, stop: &str) -> &'a Value {
    assert_eq!(run.code, 1, "{}\n{}", run.json, run.stderr);
    assert_eq!(run.json["stop"], stop, "{}", run.json);
    assert_eq!(run.json["found"], Value::Null, "{}", run.json);
    &run.json
}

/// PERMUTE-1: a function far from its reference is refused before the permuter runs.
#[test]
fn permute_1_a_far_function_is_refused() {
    let world = permute_world(RETURNS_ZERO);

    let run = permute(&world, Some(SAVES_EDI_FIRST), &[]);

    let report = stopped(&run, "gate");
    assert_eq!(report["near"], false, "{report}");
    assert_eq!(report["tried"], 0, "{report}");
}

/// PERMUTE-1: `--force` runs the permuter past the gate.
#[test]
fn permute_1_force_passes_the_gate() {
    let world = permute_world(RETURNS_ZERO);

    let run = permute(&world, Some(SAVES_EDI_FIRST), &["--force"]);

    let report = succeeds(&run);
    assert!(report["found"].is_string(), "{report}");
}

/// PERMUTE-1: a function that already matches needs no permuter.
#[test]
fn permute_1_a_match_needs_no_permuter() {
    let world = permute_world(SAVES_EDI_FIRST);

    let run = permute(&world, None, &[]);

    let report = succeeds(&run);
    assert_eq!(report["already_matches"], true, "{report}");
    assert_eq!(report["tried"], 0, "{report}");
}

/// PERMUTE-2: a zero-score output whose rebuild matches is found.
#[test]
fn permute_2_a_rebuilt_match_is_found() {
    let world = permute_world(&adds_two());

    let run = permute(&world, Some(SAVES_EDI_FIRST), &[]);

    let report = succeeds(&run);
    assert_eq!(report["near"], true, "{report}");
    assert_eq!(report["stop"], Value::Null, "{report}");
    assert!(report["tried"].as_u64() > Some(0), "{report}");
    let found = report["found"].as_str().expect("found");
    assert!(found.ends_with("source.c"), "{report}");
    assert_eq!(
        fs::read(found).expect("found source"),
        coff_function(SAVES_EDI_FIRST)
    );
}

/// PERMUTE-2: a zero-score output whose rebuild differs is not trusted.
#[test]
fn permute_2_a_score_without_a_rebuilt_match_is_not_found() {
    let world = permute_world(&adds_two());

    let run = permute(&world, Some(SAVES_ESI_FIRST), &[]);

    stopped(&run, "exhausted");
}

/// PERMUTE-3: the permuter stops on its budget, a stall and its timeout, each typed.
#[test]
fn permute_3_the_permuter_stops_on_its_limits() {
    let world = permute_world(&adds_two());

    let budget = permute(&world, None, &["--limit", "2", "--timeout", "30"]);
    let stall = permute(&world, None, &["--stall", "2", "--timeout", "30"]);
    let timeout = permute(&world, None, &["--timeout", "0"]);

    assert!(
        stopped(&budget, "budget")["tried"].as_u64() >= Some(3),
        "{}",
        budget.json
    );
    stopped(&stall, "stall");
    stopped(&timeout, "timeout");
}

/// PERMUTE-3: a stop ends every process the permuter started, so none writes to
/// its directory once `rbit permute` returns.
#[test]
fn permute_3_a_stop_ends_the_permuters_children() {
    let world = permute_world(&adds_two());

    let run = world.rbit_env(
        &[("PERMUTER_LATE", "1")],
        &[
            "permute",
            "--step",
            "compile.main",
            "--symbol",
            "_f",
            "--limit",
            "2",
            "--timeout",
            "30",
        ],
    );

    let report = stopped(&run, "budget");
    let late = std::path::Path::new(report["dir"].as_str().expect("dir")).join("late");
    let before = fs::metadata(&late).expect("the background child ran").len();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let after = fs::metadata(&late).expect("late").len();
    assert_eq!(
        before,
        after,
        "a child of the permuter still writes {}",
        late.display()
    );
}
