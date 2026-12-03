//! Finding a tool's commands by name, as a project step or `rbit tool which` names them.

use std::fs;
use std::path::Path;

use super::{COMPILER, World, succeeds};

/// A world whose fake compiler installs as `bin/tool.exe` with no `bin` map, as decomp.me
/// compilers do.
fn unmapped() -> World {
    let world = World::new();
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog");
    let text = text
        .replace(&format!("bin = {{ cc = \"{COMPILER}\" }}\n"), "")
        .replace(&format!("as = \"{COMPILER}\""), "as = \"bin/tool.exe\"");
    fs::write(&catalog, text).expect("catalog");
    succeeds(&world.rbit(&["tool", "install", "fake-cc"]));
    world
}

/// TOOLS-1: a command named without `.exe` finds the nested `.exe` on every host.
#[test]
fn tools_1_command_named_without_exe_finds_nested_exe() {
    let world = unmapped();
    let which = succeeds(&world.rbit(&["tool", "which", "fake-cc", "tool"]))["path"]
        .as_str()
        .expect("path")
        .to_owned();
    assert!(Path::new(&which).ends_with("bin/tool.exe"), "{which}");
}

/// TOOLS-2: without a `bin` map and a command name, the error names the files in `bin/`.
#[test]
fn tools_2_unmapped_tool_names_files_in_bin() {
    let world = unmapped();
    let run = world.rbit(&["tool", "which", "fake-cc"]);
    assert_eq!(run.code, 2, "{}", run.json);
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("tool.exe")),
        "{}",
        run.json
    );
}

/// Installs a host tool `zipped` from a zip of `files`, written with no Unix modes, with
/// `extra` appended to its catalog entry.
#[cfg(unix)]
fn zipped(world: &World, files: &[(&str, &[u8])], extra: &str) {
    use std::io::Write as _;

    let mirror = world.temp.path().join("mirror").join("tool.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&mirror).expect("zip"));
    // The MS-DOS host system leaves the entry with no Unix mode, as gc-wii-binutils' zip does.
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .system(zip::System::Dos);
    for (name, bytes) in files {
        zip.start_file(*name, options).expect("entry");
        zip.write_all(bytes).expect("entry");
    }
    zip.finish().expect("zip");
    let pin = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
        fs::read(&mirror).expect("zip"),
    ));
    let catalog = world.temp.path().join("catalog.toml");
    let entry = format!(
        "[tools.zipped]\nkind = \"compiler\"\nversion = \"1\"\nruns = \"host\"\nbin = {{ cc = \"bin/cc\" }}\n\
         {extra}[[tools.zipped.get]]\nurl = {url:?}\nsha256 = \"{pin}\"\n",
        url = mirror.display().to_string(),
    );
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog") + &entry,
    )
    .expect("catalog");
    succeeds(&world.rbit(&["tool", "install", "zipped"]));
}

/// TOOLS-6: a `bin` command from a zip that stores no file modes is executable.
#[cfg(unix)]
#[test]
fn tools_6_command_unpacked_without_file_modes_runs() {
    let world = World::new();
    zipped(&world, &[("bin/cc", b"#!/bin/sh\nexit 0\n")], "");

    let run = world.rbit(&["tool", "run", "zipped:cc"]);

    assert_eq!(run.code, 0, "{}\n{}", run.json, run.stderr);
}

/// TOOLS-14: a host tool run sets the entry's `env`, with `${TOOLCHAIN}` its install.
#[cfg(unix)]
#[test]
fn tools_14_host_tool_run_gets_catalog_environment() {
    let world = World::new();
    zipped(
        &world,
        &[
            ("bin/cc", b"#!/bin/sh\ntest -f \"$LIBDIR/marker\"\n"),
            ("lib/marker", b""),
        ],
        "env = { LIBDIR = \"${TOOLCHAIN}/lib\" }\n",
    );

    let run = world.rbit(&["tool", "run", "zipped:cc"]);

    assert_eq!(run.code, 0, "{}\n{}", run.json, run.stderr);
}

/// The ids and kinds of the rows `rbit` printed for a tool listing.
fn rows(run: &super::Run) -> Vec<(String, String)> {
    succeeds(run)
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["id"].as_str().expect("id").to_owned(),
                row["kind"].as_str().expect("kind").to_owned(),
            )
        })
        .collect()
}

/// A world whose catalog holds the compiler `fake-cc` and the add-on `fake-addon`.
fn with_addon() -> World {
    let world = World::new();
    world.addon(b"-- add-on\n", "");
    world
}

/// TOOLS-15: `--kind` keeps the entries of one kind, refuses an unknown one, and the MCP
/// `tool_list` takes the same `kind`.
#[test]
fn tools_15_list_takes_kind() {
    let world = with_addon();
    let listed = rows(&world.rbit(&["tool", "list", "--kind", "addon"]));
    assert!(listed.iter().all(|(_, kind)| kind == "addon"), "{listed:?}");
    assert!(
        listed.iter().any(|(id, _)| id == "fake-addon"),
        "{listed:?}"
    );

    let unknown = world.rbit(&["tool", "list", "--kind", "nonsense"]);
    assert_eq!(unknown.code, 2, "{}", unknown.json);
    let error = unknown.json["error"].as_str().expect("error");
    assert!(
        ["nonsense", "compiler", "addon"]
            .iter()
            .all(|word| error.contains(word)),
        "{error}"
    );

    let replies = super::mcp::session(
        &world,
        &[(
            "tools/call",
            serde_json::json!({ "name": "tool_list", "arguments": { "kind": "addon" } }),
        )],
    );
    let text = replies[0]["content"][0]["text"].as_str().expect("text");
    let rows: serde_json::Value = serde_json::from_str(text).expect("JSON");
    let rows = rows.as_array().expect("rows");
    assert!(
        !rows.is_empty() && rows.iter().all(|row| row["kind"] == "addon"),
        "{text}"
    );
}

/// TOOLS-16: `rbit compilers` is `rbit tool list --kind compiler`.
#[test]
fn tools_16_compilers_lists_compilers() {
    let world = with_addon();
    succeeds(&world.rbit(&["tool", "install", "fake-cc"]));
    let compilers = rows(&world.rbit(&["compilers", "--installed"]));
    assert_eq!(
        compilers,
        rows(&world.rbit(&["tool", "list", "--kind", "compiler", "--installed"]))
    );
    assert!(
        compilers.iter().any(|(id, _)| id == "fake-cc"),
        "{compilers:?}"
    );
    assert!(compilers.iter().all(|(_, kind)| kind == "compiler"));
    let filtered = rows(&world.rbit(&["compilers", "copies its input"]));
    assert_eq!(filtered.len(), 1, "{filtered:?}");
}

/// TOOLS-17: a re-pinned add-on with an unchanged version is installed again.
#[test]
fn tools_17_repinned_addon_is_installed_again() {
    use sha2::Digest as _;

    let world = with_addon();
    succeeds(&world.rbit(&["tool", "install", "fake-addon"]));
    let installed = world
        .home()
        .join("tools")
        .join("fake-addon")
        .join("1")
        .join("init.lua");
    assert_eq!(fs::read(&installed).expect("installed"), b"-- add-on\n");

    let old = hex::encode(sha2::Sha256::digest(b"-- add-on\n"));
    let script: &[u8] = b"-- add-on, edited\n";
    let new = hex::encode(sha2::Sha256::digest(script));
    fs::write(world.temp.path().join("mirror").join("init.lua"), script).expect("mirror");
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog");
    fs::write(&catalog, text.replace(&old, &new)).expect("catalog");

    succeeds(&world.rbit(&["tool", "install", "fake-addon"]));
    assert_eq!(fs::read(&installed).expect("installed"), script);
}

/// TOOLS-17: a script edited on disk under unchanged pins is kept, for verification to refuse.
#[test]
fn tools_17_locally_edited_addon_is_kept() {
    let world = with_addon();
    succeeds(&world.rbit(&["tool", "install", "fake-addon"]));
    let installed = world
        .home()
        .join("tools")
        .join("fake-addon")
        .join("1")
        .join("init.lua");
    fs::write(&installed, b"-- tampered\n").expect("edits");

    succeeds(&world.rbit(&["tool", "install", "fake-addon"]));
    assert_eq!(fs::read(&installed).expect("installed"), b"-- tampered\n");
}
