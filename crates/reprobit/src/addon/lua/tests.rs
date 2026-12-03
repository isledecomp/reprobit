use super::{Verdict, propose};
use crate::binary::function;
use crate::script::fixtures::coff;
use crate::script::{Limits, Script};

/// One recorded call of the msvc-4x binary's `propose`, and what it printed.
#[derive(serde::Deserialize)]
struct Recorded {
    built: String,
    reference: String,
    symbol: String,
    proposals: Vec<Vec<String>>,
}

fn recorded() -> Vec<Recorded> {
    serde_json::from_str(include_str!("old_proposals.json")).expect("the recording parses")
}

fn msvc_4x() -> Script {
    let source = include_bytes!("../../../../../catalog/addons/msvc-4x/init.lua");
    Script::load(source, "init.lua", Limits::default()).expect("init.lua loads")
}

#[test]
/// ADDON-11.
fn addon_11_init_lua_proposes_what_binary_proposed() {
    let script = msvc_4x();
    let recorded = recorded();
    assert!(
        recorded.len() >= 8,
        "the recording holds the binary's calls"
    );

    for (index, call) in recorded.iter().enumerate() {
        let built = hex::decode(&call.built).expect("built is hex");
        let reference = hex::decode(&call.reference).expect("reference is hex");

        let report = propose(&script, &built, &reference, &call.symbol).expect("proposes");

        let applied: Vec<_> = report
            .applied
            .iter()
            .map(|each| each.args.clone())
            .collect();
        assert_eq!(applied, call.proposals, "call {index}");
        assert!(
            report.refused.is_empty(),
            "call {index}: {:?}",
            report.refused
        );
        for each in &report.applied {
            assert_eq!(
                code(&each.object),
                code(&reference),
                "call {index}: {:?} rebuilds the reference",
                each.args
            );
        }
    }
}

const MOV_EAX_1: [u8; 5] = [0xb8, 1, 0, 0, 0];
const MOV_EAX_2: [u8; 5] = [0xb8, 2, 0, 0, 0];
const MOV_ECX_2: [u8; 5] = [0xb9, 2, 0, 0, 0];
const ADD_EAX_2: [u8; 3] = [0x83, 0xc0, 2];
const RET: u8 = 0xc3;

fn load(source: &str) -> Script {
    Script::load(source.as_bytes(), "test.lua", Limits::default()).expect("the script loads")
}

fn object(parts: &[&[u8]]) -> Vec<u8> {
    coff("_f", &parts.concat(), &[])
}

fn code(object: &[u8]) -> Vec<u8> {
    function(object, "_f").expect("_f is in the object").bytes
}

/// A script that proposes `order` as a schedule of `_f`, with `extra` after it.
fn scheduling(order: &str, extra: &str) -> Script {
    load(&format!(
        "function propose(built, reference, symbol)
           return {{ {{ 'schedule', '--symbol', symbol, '--order', '{order}'{extra} }} }}
         end"
    ))
}

#[test]
fn addon_8_honest_proposal_is_applied() {
    // The two moves are independent, so the reference may hold them in either order.
    let built = object(&[&MOV_EAX_1, &MOV_ECX_2, &[RET]]);
    let reference = object(&[&MOV_ECX_2, &MOV_EAX_1, &[RET]]);

    let report = propose(&scheduling("1,0,2", ""), &built, &reference, "_f").expect("proposes");

    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let [applied] = report.applied.as_slice() else {
        panic!("one proposal applies: {report:?}");
    };
    assert_eq!(applied.args[0], "schedule");
    assert_eq!(code(&applied.object), code(&reference));
    assert_ne!(
        code(&built),
        code(&reference),
        "the built object is untouched"
    );
}

#[test]
fn addon_8_proposal_that_breaks_dependence_is_refused_with_checkers_reason() {
    // The add reads the move's result, so they cannot swap.
    let built = object(&[&MOV_EAX_1, &ADD_EAX_2, &[RET]]);
    let reference = object(&[&ADD_EAX_2, &MOV_EAX_1, &[RET]]);
    let mut probe = built.clone();
    let reason = reprobit_check::rewrite(
        &mut probe,
        &["schedule", "--symbol", "_f", "--order", "1,0,2"],
    )
    .expect_err("the checker refuses the order")
    .to_string();

    let report = propose(&scheduling("1,0,2", ""), &built, &reference, "_f").expect("proposes");

    assert!(report.applied.is_empty(), "{:?}", report.applied);
    let [refused] = report.refused.as_slice() else {
        panic!("one proposal is refused: {report:?}");
    };
    assert_eq!(refused.args[..2], ["schedule", "--symbol"]);
    assert_ne!(reason, "");
    assert!(refused.reason.contains(&reason), "{}", refused.reason);
}

#[test]
/// ADDON-9.
fn addon_9_script_that_claims_equivalence_does_not_make_pair_equivalent() {
    let built = object(&[&MOV_EAX_1, &[RET]]);
    let reference = object(&[&MOV_EAX_2, &[RET]]);
    let script = load(
        "function propose()
           return { equivalent = true, matched = true, grade = 100, score = 1.0 }
         end",
    );

    let report = propose(&script, &built, &reference, "_f").expect("proposes");

    assert!(report.applied.is_empty());
    assert!(
        matches!(report.verdict, Verdict::Differs(_)),
        "{:?}",
        report.verdict
    );
}

#[test]
/// ADDON-9.
fn addon_9_extra_fields_on_proposal_neither_apply_it_nor_excuse_it() {
    let claims = ", equivalent = true, matched = true, grade = 100";
    let built = object(&[&MOV_EAX_1, &ADD_EAX_2, &[RET]]);
    let reference = object(&[&MOV_EAX_2, &[RET]]);

    let report = propose(&scheduling("1,0,2", claims), &built, &reference, "_f").expect("proposes");

    assert!(report.applied.is_empty(), "{:?}", report.applied);
    assert_eq!(report.refused.len(), 1);
    assert_eq!(report.refused[0].args.len(), 5, "only the strings are read");
    assert!(matches!(report.verdict, Verdict::Differs(_)));
}

#[test]
/// ADDON-9.
fn addon_9_pair_validator_accepts_is_equivalent_whatever_script_returns() {
    let built = object(&[&MOV_EAX_1, &MOV_ECX_2, &[RET]]);
    let reference = built.clone();
    let script = load("function propose() return { equivalent = false, matched = false } end");

    let report = propose(&script, &built, &reference, "_f").expect("proposes");

    assert!(report.applied.is_empty() && report.refused.is_empty());
    assert_eq!(report.verdict, Verdict::Equivalent);
}

#[test]
fn addon_8_script_that_returns_wrong_shape_fails() {
    let built = object(&[&MOV_EAX_1, &[RET]]);
    for source in [
        "function propose() return 7 end",
        "function propose() return { 'schedule' } end",
        "function propose() return { { {} } } end",
        "function propose() error('no') end",
    ] {
        let failed = propose(&load(source), &built, &built, "_f");

        assert!(failed.is_err(), "{source} was accepted");
    }
}

#[test]
fn addon_8_script_without_propose_fails_naming_it() {
    let built = object(&[&MOV_EAX_1, &[RET]]);

    let failed = propose(&load("x = 1"), &built, &built, "_f").expect_err("fails");

    assert!(failed.to_string().contains("propose"), "{failed}");
}

/// What `init.lua` proposes for `_f` in `built` against `reference`, each chain applied by
/// the host with the reference's bytes.
fn msvc_4x_chains(built: &[&[u8]], reference: &[&[u8]]) -> Vec<Vec<String>> {
    let (built, reference) = (object(built), object(reference));
    let report = propose(&msvc_4x(), &built, &reference, "_f").expect("proposes");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    for each in &report.applied {
        assert_eq!(code(&each.object), code(&reference), "{:?}", each.args);
    }
    report.applied.into_iter().map(|each| each.args).collect()
}

#[test]
/// ADDON-10.
fn addon_10_init_lua_proposes_swapping_independent_moves() {
    let chains = msvc_4x_chains(
        &[&MOV_EAX_1, &MOV_ECX_2, &[RET]],
        &[&MOV_ECX_2, &MOV_EAX_1, &[RET]],
    );

    assert_eq!(chains, [["schedule", "--symbol", "_f", "--order", "1,0,2"]]);
}

#[test]
/// ADDON-10.
fn addon_10_init_lua_chains_mirrored_compare_and_rename() {
    // `mov eax, [esp+4]`, `mov ecx, [esp+8]`, `cmp eax, ecx`, `jl +2`, `mov eax, ecx`,
    // `mov edx, 0`, `ret`; the reference loads `edx`, compares `edx, eax` and takes `jg`.
    let (load_eax, clear_edx): (&[u8], &[u8]) = (&[0x8b, 0x44, 0x24, 0x04], &[0xba, 0, 0, 0, 0]);
    let built: [&[u8]; 7] = [
        load_eax,
        &[0x8b, 0x4c, 0x24, 0x08],
        &[0x3b, 0xc1],
        &[0x7c, 0x02],
        &[0x8b, 0xc1],
        clear_edx,
        &[RET],
    ];
    let reference: [&[u8]; 7] = [
        load_eax,
        &[0x8b, 0x54, 0x24, 0x08],
        &[0x39, 0xc2],
        &[0x7f, 0x02],
        &[0x8b, 0xc2],
        clear_edx,
        &[RET],
    ];

    let chains = msvc_4x_chains(&built, &reference);

    assert_eq!(
        chains,
        [[
            "exchange",
            "--symbol",
            "_f",
            "--at",
            "2",
            "rename",
            "--symbol",
            "_f",
            "--map",
            "1:ecx:edx,2:ecx:edx,4:ecx:edx"
        ]]
    );
}
