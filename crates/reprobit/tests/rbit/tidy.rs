//! TIDY-1 to TIDY-7: `rbit tidy` lists mangled `extern "C"` declarations, and `--accept`
//! rewrites their calls into C++ only where every function's verdict stays. The fake compiler
//! copies `main.old` while the source still calls the constructor over `__nw__`, else `main.new`.
//! It is a batch file on Windows and a shell script elsewhere, as `World::with_pin`'s is.

#![cfg(test)]

use std::fs;

use serde_json::{Value, json};

use super::score::{ONE, TWO, object};
use super::{Run, World, succeeds};

const PICKS: &[u8] = if cfg!(windows) {
    concat!(
        "@echo off\r\n:next\r\nif not \"%~3\"==\"\" (shift & goto next)\r\n",
        // `copy` reads `/` as a switch; compilers take either separator.
        "set \"from=%~1\"\r\nset \"to=%~2\"\r\nset \"from=%from:/=\\%\"\r\nset \"to=%to:/=\\%\"\r\n",
        "for %%f in (\"%from%\") do set \"stem=%%~dpnf\"\r\nset \"pick=old\"\r\n",
        "findstr /l /c:\"__ct__7PhysicsFv(__nw__\" \"%from%\" >nul\r\n",
        "if errorlevel 1 set \"pick=new\"\r\ncopy /b /y \"%stem%.%pick%\" \"%to%\" >nul\r\n",
    )
    .as_bytes()
} else {
    b"#!/bin/sh\nwhile [ $# -gt 2 ]; do shift; done\nif grep -q \"__ct__7PhysicsFv(__nw__\" \"$1\"; then cp \"${1%.cpp}.old\" \"$2\"; else cp \"${1%.cpp}.new\" \"$2\"; fi\n"
};

const SOURCE: &str = "class PArray {\npublic:\n    int n;\n};\nclass Physics {\npublic:\n    int x;\n};\nextern \"C\" void* __nw__FUi(unsigned);\nextern \"C\" void* __ct__7PhysicsFv(void*);\nextern \"C\" void __dt__6PArrayFv(void*, int);\nextern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(PArray* p) {\n    Physics* q = (Physics*)__ct__7PhysicsFv(__nw__FUi(0x40));\n    if (p) __dt__6PArrayFv(p, 1);\n    Add__6PArrayFPv(p, q);\n}\n";

/// A unit whose reference holds `_f` as `ONE` and `Add__6PArrayFPv`; the compiler builds
/// `main.old` while the constructor call stays and `main.new` once it is gone.
fn tidy_world(old: &[u8], new: &[u8]) -> World {
    let world = World::with_compiler(PICKS, None);
    world.edit(
        "reprobit.toml",
        "name = \"demo\"\n\n[toolchain]\ncompiler = \"fake-cc\"\n\n[[step]]\nid = \"compile.main\"\nprogram = \"cc\"\nargs = [\"${SOURCE}/main.cpp\", \"main.obj\"]\ninputs = [\"source/main.cpp\", \"source/main.old\", \"source/main.new\"]\noutputs = [\"main.obj\"]\nreference-object = \"reference/main.obj\"\n",
    );
    let project = world.project();
    let unit = |f: &[u8]| object(&[("_f", f, None), ("Add__6PArrayFPv", ONE, None)]);
    fs::write(project.join("main.cpp"), SOURCE).expect("main.cpp");
    fs::write(project.join("main.old"), unit(old)).expect("main.old");
    fs::write(project.join("main.new"), unit(new)).expect("main.new");
    fs::write(project.join("reference/main.obj"), unit(ONE)).expect("reference");
    succeeds(&world.rbit(&["setup"]));
    world
}

fn source(world: &World) -> String {
    fs::read_to_string(world.project().join("main.cpp")).expect("main.cpp")
}

fn edits(run: &Run) -> &Vec<Value> {
    run.json["edits"].as_array().expect("edits")
}

fn status_of<'a>(run: &'a Run, before: &str) -> &'a Value {
    edits(run)
        .iter()
        .find(|edit| {
            edit["before"]
                .as_str()
                .is_some_and(|text| text.contains(before))
        })
        .map_or_else(
            || panic!("no edit for {before}: {}", run.json),
            |edit| &edit["status"],
        )
}

/// TIDY-1: the listing names each extern's class, method, kind, owners and calls.
#[test]
fn tidy_1_lists_each_mangled_extern_with_class_owners_and_calls() {
    let world = tidy_world(ONE, ONE);

    let run = world.rbit(&["tidy"]);

    let json = succeeds(&run);
    let externs = json["externs"].as_array().expect("externs");
    let add = externs
        .iter()
        .find(|item| item["symbol"] == "Add__6PArrayFPv")
        .expect("Add");
    assert_eq!(add["demangled"], "PArray::Add(void*)", "{json}");
    assert_eq!(add["class"], "PArray");
    assert_eq!(add["method"], "Add");
    assert_eq!(add["kind"], "method");
    assert_eq!(add["class_declared"], true);
    assert_eq!(add["class_defined"], true);
    assert_eq!(add["class_file"], "main.cpp");
    assert_eq!(
        add["owners"],
        json!([{ "unit": "compile.main", "via": "reference-object" }])
    );
    assert_eq!(add["calls"].as_array().map(Vec::len), Some(1));
    assert_eq!(add["other_uses"], 0);
    let kinds: Vec<&str> = externs
        .iter()
        .filter_map(|item| item["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        ["method", "constructor", "destructor", "new"],
        "{json}"
    );
}

/// TIDY-6: without `--accept` nothing is written.
#[test]
fn tidy_6_listing_writes_nothing() {
    let world = tidy_world(ONE, ONE);

    let run = world.rbit(&["tidy"]);

    succeeds(&run);
    assert_eq!(source(&world), SOURCE);
    assert!(run.json.get("edits").is_none(), "{}", run.json);
}

/// TIDY-2: a constructor over a `__nw__` call becomes `new`, and the declarations nothing uses go.
#[test]
fn tidy_2_accept_rewrites_constructor_over_new_and_drops_unused_declarations() {
    let world = tidy_world(ONE, ONE);

    let run = world.rbit(&["tidy", "--accept"]);

    succeeds(&run);
    let text = source(&world);
    assert!(text.contains("Physics* q = new Physics();"), "{text}");
    assert_eq!(status_of(&run, "__ct__7PhysicsFv"), "kept", "{}", run.json);
    assert!(!text.contains("__ct__7PhysicsFv"), "{text}");
    assert!(!text.contains("__nw__FUi"), "{text}");
    assert!(text.contains("    Physics();\n"), "{text}");
    assert_eq!(run.json["reverted"], 0, "{}", run.json);
}

/// TIDY-3: a destructor behind a null test becomes a braced `delete`.
#[test]
fn tidy_3_accept_rewrites_destructor_behind_null_test() {
    let world = tidy_world(ONE, ONE);

    let run = world.rbit(&["tidy", "--accept"]);

    succeeds(&run);
    let text = source(&world);
    assert!(text.contains("if (p) { delete p; }"), "{text}");
    assert!(text.contains("((PArray*)(p))->Add(q);"), "{text}");
    assert!(text.contains("    ~PArray();\n"), "{text}");
}

/// TIDY-4: an edit that changes a function's verdict is put back and reported; the edits that
/// keep every verdict stay.
#[test]
fn tidy_4_accept_reverts_edit_that_changes_verdict() {
    let world = tidy_world(ONE, TWO);

    let run = world.rbit(&["tidy", "--accept"]);

    assert_eq!(run.code, 0, "{}\n{}", run.json, run.stderr);
    let text = source(&world);
    assert!(text.contains("__ct__7PhysicsFv(__nw__FUi(0x40))"), "{text}");
    assert_eq!(
        status_of(&run, "__ct__7PhysicsFv"),
        "reverted",
        "{}",
        run.json
    );
    let reverted = edits(&run)
        .iter()
        .find(|edit| edit["status"] == "reverted")
        .expect("a reverted edit");
    assert_eq!(
        reverted["changed"],
        json!(["compile.main: _f"]),
        "{}",
        run.json
    );
    assert!(run.json["reverted"].as_u64() >= Some(1), "{}", run.json);
    assert!(text.contains("if (p) { delete p; }"), "{text}");
}

/// TIDY-5: a form tidy does not rewrite is left and reported with its reason.
#[test]
fn tidy_5_accept_leaves_and_reports_forms_it_does_not_rewrite() {
    let world = tidy_world(ONE, ONE);
    let text = format!(
        "{SOURCE}extern \"C\" void __dl__FPv(void*);\nvoid g(void* p) {{ __dl__FPv(p); }}\n"
    );
    world.edit("main.cpp", &text);

    let run = world.rbit(&["tidy", "--accept"]);

    succeeds(&run);
    assert!(source(&world).contains("__dl__FPv(p);"));
    let skipped = edits(&run)
        .iter()
        .find(|edit| edit["symbol"] == "__dl__FPv")
        .expect("an edit for __dl__FPv");
    assert_eq!(skipped["status"], "skipped", "{}", run.json);
    assert!(
        skipped["reason"]
            .as_str()
            .is_some_and(|why| why.contains("delete")),
        "{}",
        run.json
    );
}

/// A tidy world whose only call is an array allocation of `short`, with `sizes` appended to
/// `reprobit.toml` when given.
fn array_world(sizes: Option<&str>) -> World {
    let world = tidy_world(ONE, ONE);
    world.edit(
        "main.cpp",
        "extern \"C\" void* __nwa__FUi(unsigned);\nvoid f(int n) {\n    short* b = (short*)__nwa__FUi(2 * n);\n}\n",
    );
    if let Some(sizes) = sizes {
        let file = world.project().join("reprobit.toml");
        let text = fs::read_to_string(&file).expect("project file");
        fs::write(file, format!("{text}\n{sizes}")).expect("project file");
    }
    world
}

/// TIDY-7: the project's `[tidy.sizes]` gives the element size, so the array allocation is rewritten.
#[test]
fn tidy_7_project_sizes_rewrite_array_allocation() {
    let world = array_world(Some("[tidy.sizes]\nshort = 2\n"));

    let run = world.rbit(&["tidy", "--accept"]);

    succeeds(&run);
    let text = source(&world);
    assert!(text.contains("short* b = new short[n];"), "{text}");
    assert_eq!(status_of(&run, "__nwa__FUi"), "kept", "{}", run.json);
}

/// TIDY-7: a project without `[tidy.sizes]` leaves the allocation, naming the table and the type.
#[test]
fn tidy_7_missing_sizes_skip_allocation_naming_table() {
    let world = array_world(None);

    let run = world.rbit(&["tidy", "--accept"]);

    succeeds(&run);
    assert!(source(&world).contains("(short*)__nwa__FUi(2 * n)"));
    let edit = edits(&run)
        .iter()
        .find(|edit| edit["symbol"] == "__nwa__FUi")
        .expect("an edit for __nwa__FUi");
    assert_eq!(edit["status"], "skipped", "{}", run.json);
    let reason = edit["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("[tidy.sizes]") && reason.contains("short"),
        "{reason}"
    );
}
