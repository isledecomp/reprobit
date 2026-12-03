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

/// TOOLS-6: a `bin` command from a zip that stores no file modes is executable.
#[cfg(unix)]
#[test]
fn tools_6_a_command_unpacked_without_file_modes_runs() {
    use std::io::Write as _;

    let world = World::new();
    let mirror = world.temp.path().join("mirror").join("tool.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&mirror).expect("zip"));
    // The MS-DOS host system leaves the entry with no Unix mode, as gc-wii-binutils' zip does.
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .system(zip::System::Dos);
    zip.start_file("bin/cc", options).expect("entry");
    zip.write_all(b"#!/bin/sh\nexit 0\n").expect("script");
    zip.finish().expect("zip");
    let pin = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
        fs::read(&mirror).expect("zip"),
    ));
    let catalog = world.temp.path().join("catalog.toml");
    let entry = format!(
        "[tools.zipped]\nkind = \"compiler\"\nversion = \"1\"\nruns = \"host\"\nbin = {{ cc = \"bin/cc\" }}\n\
         [[tools.zipped.get]]\nurl = {url:?}\nsha256 = \"{pin}\"\n",
        url = mirror.display().to_string(),
    );
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog") + &entry,
    )
    .expect("catalog");
    succeeds(&world.rbit(&["tool", "install", "zipped"]));

    let run = world.rbit(&["tool", "run", "zipped:cc"]);

    assert_eq!(run.code, 0, "{}\n{}", run.json, run.stderr);
}
