//! The `mwcc-search` catalog add-on, run through `rbit variants` with a fake compiler that
//! matches the reference when the source it gets holds the spelling a case wants.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::variants::{search, trial_names, variants_world_with};
use super::{Run, succeeds};

/// The catalog add-on `mwcc-search`, as the repository ships it.
const MWCC_SEARCH: &[u8] = include_bytes!("../../../../catalog/addons/mwcc-search/init.lua");

/// A compiler that copies `good.o`, the reference's function, when shell test `condition`
/// holds for the source (`$1`), and `bad.o` otherwise.
fn compiler(condition: &str) -> Vec<u8> {
    format!(
        "#!/bin/sh\nwhile [ $# -gt 2 ]; do shift; done\nd=${{1%/*}}\nif {condition}; then cp \"$d/good.o\" \"$2\"; else cp \"$d/bad.o\" \"$2\"; fi\n"
    )
    .into_bytes()
}

/// Runs `mwcc-search` over `base`, which `condition` makes match once a rewrite is made.
fn run_search(base: &str, condition: &str, extra: &[&str]) -> Run {
    let world = variants_world_with(&compiler(condition), base, MWCC_SEARCH, true);
    search(&world, extra)
}

/// The rule that turned `base` into a source `condition` accepts.
fn winner(base: &str, condition: &str) -> Value {
    let run = run_search(base, condition, &[]);
    let report = succeeds(&run);
    report["found"]["name"].clone()
}

/// SEARCH-6: a seeded spelling is compiled before a generic one.
#[test]
fn search_6_seeded_spellings_come_before_generic_ones() {
    let base =
        "int f(int x) {\n    int a;\n    if (x != 0) {\n        a = 1;\n    }\n    return a;\n}\n";

    let run = run_search(base, "false", &["--rounds", "1"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    let names = trial_names(&run);
    assert_eq!(names[1], json!("truthy-for-ne-zero"), "{names:?}");
    let seeded = names
        .iter()
        .position(|name| *name == json!("truthy-for-ne-zero"));
    let generic = names
        .iter()
        .position(|name| *name == json!("local-signedness"));
    assert!(generic.is_some(), "{names:?}");
    assert!(seeded < generic, "{names:?}");
}

/// SEARCH-7: each seeded and generic rewrite makes a non-matching source match.
#[test]
fn search_7_each_rewrite_makes_miss_match() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "truthy-for-ne-zero",
            "int f(int x) {\n    if (x != 0) {\n        return 1;\n    }\n    return 0;\n}\n",
            r#"grep -q 'if (x) {' "$1""#,
        ),
        (
            "explicit-ne-zero",
            "int f(int x) {\n    if (x) {\n        return 1;\n    }\n    return 0;\n}\n",
            r#"grep -q 'if (x != 0) {' "$1""#,
        ),
        (
            "not-for-eq-zero",
            "int f(int x) {\n    if (x == 0) {\n        return 1;\n    }\n    return 0;\n}\n",
            r#"grep -q 'if (!x) {' "$1""#,
        ),
        (
            "eq-zero-for-not",
            "int f(int x) {\n    if (!x) {\n        return 1;\n    }\n    return 0;\n}\n",
            r#"grep -q 'if (x == 0) {' "$1""#,
        ),
        (
            "swap-declarations",
            "int f(int x) {\n    int a;\n    int b;\n    a = x;\n    b = x;\n    return a + b;\n}\n",
            r#"awk '/int b;/{b=NR} /int a;/{a=NR} END{exit !(a && b && b < a)}' "$1""#,
        ),
        (
            "for-to-while",
            "int f(int n) {\n    int i;\n    int s;\n    s = 0;\n    for (i = 0; i < n; i++) {\n        s += i;\n    }\n    return s;\n}\n",
            r#"grep -q 'while (i < n) {' "$1""#,
        ),
        (
            "while-to-for",
            "int f(int n) {\n    int i;\n    i = 0;\n    while (i < n) {\n        i += 2;\n    }\n    return i;\n}\n",
            r#"grep -q 'for (; i < n; ) {' "$1""#,
        ),
        (
            "pre-increment",
            "int f(int n) {\n    int i;\n    for (i = 0; i < n; i++) {\n    }\n    return i;\n}\n",
            r#"grep -q '++i) {' "$1""#,
        ),
        (
            "increment-for-plus-one",
            "int f(int n) {\n    int i;\n    i = 0;\n    i += 1;\n    return i + n;\n}\n",
            r#"grep -q 'i++;' "$1""#,
        ),
        (
            "flip-compare",
            "int f(int i, int n) {\n    if (i < n) {\n        return 1;\n    }\n    return 0;\n}\n",
            r#"grep -q 'if (n > i) {' "$1""#,
        ),
        (
            "hoist-int",
            "int f(struct S *p) {\n    int a;\n    a = p->count + p->count;\n    return a;\n}\n",
            r#"grep -q 'int t0 = p->count;' "$1" && grep -q 'a = t0 + t0;' "$1""#,
        ),
        (
            "drop-cast",
            "int f(unsigned int x) {\n    return (int)x;\n}\n",
            r#"grep -q 'return x;' "$1""#,
        ),
        (
            "local-signedness",
            "int f(int x) {\n    int a;\n    a = x;\n    return a;\n}\n",
            r#"grep -q 'unsigned int a;' "$1""#,
        ),
    ];
    for (rule, base, condition) in cases {
        assert_eq!(winner(base, condition), json!(rule), "{rule}");
    }
}

/// SEARCH-7: a construct in another function is left as it was.
#[test]
fn search_7_other_functions_are_left_alone() {
    let base = "int g(int y) {\n    if (y != 0) {\n        return 2;\n    }\n    return 3;\n}\n\nint f(int x) {\n    if (x != 0) {\n        return 1;\n    }\n    return 0;\n}\n";
    let condition = r#"grep -q 'if (x) {' "$1" && grep -q 'if (y != 0) {' "$1""#;

    let world = variants_world_with(&compiler(condition), base, MWCC_SEARCH, true);

    let run = search(&world, &[]);

    let report = succeeds(&run);
    assert_eq!(report["found"]["name"], "truthy-for-ne-zero", "{report}");
    let path = report["found"]["path"]
        .as_str()
        .expect("the written source");
    let written = fs::read_to_string(path).expect("variant");
    assert!(written.contains("if (y != 0) {"), "{written}");
}

/// SEARCH-8: the search's sources name no compiler and no file names the add-on.
#[test]
fn search_8_engine_sources_name_no_compiler() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["variants.rs", "addon/variants.rs"] {
        let text = fs::read_to_string(src.join(file))
            .expect(file)
            .to_lowercase();
        for word in ["mwcc", "codewarrior", "metrowerks", "ps2"] {
            assert!(!text.contains(word), "{file} names {word}");
        }
    }
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = fs::read_to_string(&path).expect("source");
                assert!(!text.contains("mwcc-search"), "{}", path.display());
            }
        }
    }
}
