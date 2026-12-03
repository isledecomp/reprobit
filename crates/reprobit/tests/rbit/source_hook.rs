//! The `[hooks] source` hook point: an add-on overrides a compile step before it runs.
//! The compilers are fake shell scripts that write what they were given into their output.

use std::fs;

use sha2::{Digest, Sha256};

use super::{Run, World, succeeds};

/// Writes its arguments, then `$MARK`, into its second argument.
const RECORD: &[u8] = b"#!/bin/sh\nprintf '%s|%s\\n' \"$*\" \"$MARK\" > \"$2\"\n";

/// A source add-on that appends the `// FLAGS:` line of the source to the arguments.
const FLAGS: &str = r#"
function source(input)
  local flags = input.bytes:match("// FLAGS: ([^\n]*)")
  if flags then return { append_args = { flags } } end
end
"#;

/// A world that builds `main.c` with a recording compiler and the add-on `script` hooked as a
/// source hook; the project is set up but not built.
fn hooked(script: &str) -> World {
    let world = World::with_compiler(RECORD, None);
    world.addon(script.as_bytes(), "");
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project file");
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nsource = [\"fake-addon\"]\n"),
    );
    succeeds(&world.rbit(&["setup"]));
    world
}

/// What the compiler recorded for the last build.
fn recorded(world: &World) -> String {
    fs::read_to_string(world.project().join(".reprobit/stage/build/app.bin")).expect("built")
}

fn error(run: &Run) -> &str {
    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    run.json["error"].as_str().expect("an error")
}

/// ADDON-20: a source hook appends arguments read from the source.
#[test]
fn addon_20_source_hook_appends_args_from_source() {
    let world = hooked(FLAGS);
    world.edit("main.c", "// FLAGS: -DX\nint main;\n");

    succeeds(&world.rbit(&["build"]));

    assert!(
        recorded(&world).contains("app.bin -DX|"),
        "{}",
        recorded(&world)
    );
}

/// ADDON-20: the hook's result is part of the step's cache key.
#[test]
fn addon_20_changed_flags_line_misses_cache() {
    let world = hooked(FLAGS);
    world.edit("main.c", "// FLAGS: -DX\nint main;\n");
    assert_eq!(
        succeeds(&world.rbit(&["build"]))["steps"][0]["cached"],
        false
    );
    assert_eq!(
        succeeds(&world.rbit(&["build"]))["steps"][0]["cached"],
        true
    );

    world.edit("main.c", "// FLAGS: -DY\nint main;\n");
    let rebuilt = succeeds(&world.rbit(&["build"])).clone();

    assert_eq!(rebuilt["steps"][0]["cached"], false);
    assert!(
        recorded(&world).contains("app.bin -DY|"),
        "{}",
        recorded(&world)
    );
}

/// ADDON-20: the hook add-on's own content is part of the step's cache key, so the same
/// source and step rebuild when the script that reads the source changes.
#[test]
fn addon_20_changed_hook_script_misses_cache() {
    let world = hooked(FLAGS);
    world.edit("main.c", "// FLAGS: -DX\nint main;\n");
    succeeds(&world.rbit(&["build"]));
    assert_eq!(
        succeeds(&world.rbit(&["build"]))["steps"][0]["cached"],
        true
    );

    let swapped = format!("{FLAGS}\n-- the same hook with another script\n");
    let mirror = world.temp.path().join("mirror").join("init.lua");
    fs::write(&mirror, &swapped).expect("add-on");
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog").replace(
        &hex::encode(Sha256::digest(FLAGS)),
        &hex::encode(Sha256::digest(&swapped)),
    );
    fs::write(&catalog, text).expect("catalog");
    succeeds(&world.rbit(&["tool", "remove", "fake-addon"]));
    fs::remove_file(world.project().join("reprobit.lock")).expect("lock");
    succeeds(&world.rbit(&["setup"]));
    let rebuilt = succeeds(&world.rbit(&["build"])).clone();

    assert_eq!(rebuilt["steps"][0]["cached"], false);
}

/// ADDON-20: the hook may replace the arguments and add environment.
#[test]
fn addon_20_source_hook_replaces_args_and_adds_env() {
    let world = hooked(
        r#"function source(input)
             return { args = { "x", "app.bin", input.path }, env = { MARK = "m" } }
           end"#,
    );

    succeeds(&world.rbit(&["build"]));

    assert_eq!(recorded(&world), "x app.bin main.c|m\n");
}

/// ADDON-20: a result that differs while the source's bytes and the step do not still misses
/// the cache, as the add-on's script changes with its pin and the result is keyed itself.
#[test]
fn addon_20_changed_env_result_misses_cache() {
    let world = hooked(
        r#"function source(input)
             return { env = { MARK = input.bytes:match("mark (%w+)") } }
           end"#,
    );
    world.edit("main.c", "// mark one\n");
    succeeds(&world.rbit(&["build"]));
    assert!(recorded(&world).ends_with("|one\n"), "{}", recorded(&world));

    world.edit("main.c", "// mark two\n");
    succeeds(&world.rbit(&["build"]));

    assert!(recorded(&world).ends_with("|two\n"), "{}", recorded(&world));
}

/// ADDON-20: a compiler outside the toolchain is refused, naming the add-on.
#[test]
fn addon_20_unknown_compiler_is_refused_naming_add_on() {
    let world = hooked(r#"function source(input) return { compiler = "nope" } end"#);

    let run = world.rbit(&["build"]);

    let message = error(&run);
    assert!(
        message.contains("fake-addon") && message.contains("nope"),
        "{message}"
    );
}

/// ADDON-20: a key the engine does not define is refused, naming the add-on and the key.
#[test]
fn addon_20_unknown_key_is_refused_naming_add_on() {
    let world = hooked(r"function source(input) return { flags = {} } end");

    let run = world.rbit(&["build"]);

    let message = error(&run);
    assert!(
        message.contains("fake-addon") && message.contains("flags"),
        "{message}"
    );
}

/// ADDON-20: a compiler the toolchain lists replaces the step's compiler.
#[test]
fn addon_20_listed_compiler_runs_the_step() {
    let world = hooked(r#"function source(input) return { compiler = "second-cc" } end"#);
    let script: &[u8] = b"#!/bin/sh\necho second > \"$2\"\n";
    let mirror = world.temp.path().join("mirror").join("cc2");
    fs::write(&mirror, script).expect("second compiler");
    let catalog = world.temp.path().join("catalog.toml");
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog")
            + &format!(
                "[tools.second-cc]\nkind = \"compiler\"\nversion = \"1\"\nruns = \"host\"\nbin = {{ cc = \"cc2\" }}\n\
                 [[tools.second-cc.get]]\nurl = {url:?}\nsha256 = \"{sha}\"\nas = \"cc2\"\n",
                url = mirror.display().to_string(),
                sha = hex::encode(Sha256::digest(script)),
            ),
    )
    .expect("catalog");
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");
    world.edit(
        "reprobit.toml",
        &text.replace(
            "tools = [\"fake-addon\"]",
            "tools = [\"fake-addon\", \"second-cc\"]",
        ),
    );
    succeeds(&world.rbit(&["setup"]));

    succeeds(&world.rbit(&["build"]));

    assert_eq!(recorded(&world), "second\n");
}

/// The script the catalog's `mwccps2` add-on ships.
const MWCCPS2: &[u8] = include_bytes!("../../../../catalog/addons/mwccps2/init.lua");

/// A world hooked with the shipped `mwccps2` add-on, whose catalog also holds the tool
/// `decompme/ps2/mwcps2-test`, a fake compiler that records its arguments and `MWCIncludes`.
fn mwccps2_world() -> World {
    let world = World::with_compiler(RECORD, None);
    world.addon(MWCCPS2, "");
    let script: &[u8] = b"#!/bin/sh\nprintf '%s|%s\\n' \"$*\" \"$MWCIncludes\" > \"$2\"\n";
    let mirror = world.temp.path().join("mirror").join("cc2");
    fs::write(&mirror, script).expect("second compiler");
    let catalog = world.temp.path().join("catalog.toml");
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog")
            + &format!(
                "[tools.\"decompme/ps2/mwcps2-test\"]\nkind = \"compiler\"\nversion = \"1\"\nruns = \"host\"\nbin = {{ cc = \"cc2\" }}\n\
                 [[tools.\"decompme/ps2/mwcps2-test\".get]]\nurl = {url:?}\nsha256 = \"{sha}\"\nas = \"cc2\"\n",
                url = mirror.display().to_string(),
                sha = hex::encode(Sha256::digest(script)),
            ),
    )
    .expect("catalog");
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");
    world.edit(
        "reprobit.toml",
        &format!(
            "{}\n[hooks]\nsource = [\"fake-addon\"]\n",
            text.replace(
                "tools = [\"fake-addon\"]",
                "tools = [\"fake-addon\", \"decompme/ps2/mwcps2-test\"]"
            )
        ),
    );
    succeeds(&world.rbit(&["setup"]));
    world
}

/// ADDON-21, ADDON-22: the add-on picks the compiler and flags from a source's first lines, and
/// sets `MWCIncludes` for the mwccps2 compiler it picked.
#[test]
fn addon_21_mwccps2_reads_compiler_and_flags_lines() {
    let world = mwccps2_world();
    world.edit(
        "main.c",
        "// COMPILER: mwcps2-test\n// FLAGS: -inline off\nint main;\n",
    );

    succeeds(&world.rbit(&["build"]));

    assert!(
        recorded(&world).ends_with(" -inline off|.\n"),
        "{}",
        recorded(&world)
    );
}

/// ADDON-21: a line past the fourth is not read.
#[test]
fn addon_21_mwccps2_ignores_fifth_line() {
    let world = mwccps2_world();
    world.edit(
        "main.c",
        "\n\n\n\n// FLAGS: -inline off\n// COMPILER: mwcps2-test\n",
    );

    succeeds(&world.rbit(&["build"]));

    assert!(
        !recorded(&world).contains("-inline"),
        "{}",
        recorded(&world)
    );
    assert!(recorded(&world).ends_with("|\n"), "{}", recorded(&world));
}

/// ADDON-22: a compiler that is not mwccps2 gets no `MWCIncludes`.
#[test]
fn addon_22_mwccps2_leaves_other_compilers_without_mwcincludes() {
    let world = mwccps2_world();
    world.edit("main.c", "// FLAGS: -O2\n");

    succeeds(&world.rbit(&["build"]));

    assert!(recorded(&world).contains(" -O2|"), "{}", recorded(&world));
    assert!(recorded(&world).ends_with("|\n"), "{}", recorded(&world));
}

/// ADDON-20: a source hook outside `toolchain.tools` is refused, naming it.
#[test]
fn addon_20_source_hook_outside_toolchain_is_refused() {
    let world = World::new();
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project");
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nsource = [\"nope\"]\n"),
    );

    let run = world.rbit(&["build"]);

    assert!(error(&run).contains("nope"), "{}", error(&run));
}
