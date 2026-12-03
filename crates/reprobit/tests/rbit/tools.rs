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
fn tools_1_a_command_named_without_exe_finds_the_nested_exe() {
    let world = unmapped();
    let which = succeeds(&world.rbit(&["tool", "which", "fake-cc", "tool"]))["path"]
        .as_str()
        .expect("path")
        .to_owned();
    assert!(Path::new(&which).ends_with("bin/tool.exe"), "{which}");
}

/// TOOLS-2: without a `bin` map and a command name, the error names the files in `bin/`.
#[test]
fn tools_2_an_unmapped_tool_names_the_files_in_its_bin() {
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
fn tools_6_a_command_unpacked_without_file_modes_runs() {
    let world = World::new();
    zipped(&world, &[("bin/cc", b"#!/bin/sh\nexit 0\n")], "");

    let run = world.rbit(&["tool", "run", "zipped:cc"]);

    assert_eq!(run.code, 0, "{}\n{}", run.json, run.stderr);
}

/// TOOLS-14: a host tool run sets the entry's `env`, with `${TOOLCHAIN}` its install.
#[cfg(unix)]
#[test]
fn tools_14_a_host_tool_run_gets_its_catalog_environment() {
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
