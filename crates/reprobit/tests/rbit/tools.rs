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
