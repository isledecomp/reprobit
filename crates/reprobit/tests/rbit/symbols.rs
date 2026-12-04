//! The `[hooks] symbols` hook: an add-on reads the symbol map in place of the built-in
//! reader. The linked image is built here and the add-on is a local script, so no
//! compiler is needed.

use std::fs;

use sha2::{Digest, Sha256};

use super::score::{SPLAT_MAP, grade_of, grades, linked_built, linked_world};
use super::{Run, World, succeeds};

/// A map in a format the built-in reader refuses: `name,address,size` in decimal.
const COMMA_MAP: &str = "_exact,1048576,8\n_linked,1048584,8\n_off,1048592,8\n";

/// Reads `COMMA_MAP`'s format.
const COMMA_READER: &str = r#"
function symbols(input)
  local out = {}
  for name, address, size in input.bytes:gmatch("([^,\n]+),(%d+),(%d+)") do
    out[#out + 1] = { name = name, address = tonumber(address), size = tonumber(size) }
  end
  return out
end
"#;

/// A built linked world with `script` hooked as the project's `symbols` add-on.
fn symbols_world(map: &str, script: &str) -> World {
    let world = linked_world(map, &linked_built());
    world.addon(script.as_bytes(), "");
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project file");
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nsymbols = \"fake-addon\"\n"),
    );
    succeeds(&world.rbit(&["setup"]));
    world
}

/// A world whose `symbols` add-on returns the Lua list `entries`.
fn returning(entries: &str) -> World {
    symbols_world(
        SPLAT_MAP,
        &format!("function symbols(input) return {entries} end"),
    )
}

fn error(run: &Run) -> &str {
    run.json["error"].as_str().expect("an error")
}

/// ADDON-30: an add-on reads a map format the built-in reader refuses, and the functions grade.
#[test]
fn addon_30_symbols_add_on_reads_format_built_in_refuses() {
    let world = symbols_world(COMMA_MAP, COMMA_READER);

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(grade_of(&run, "_exact").as_deref(), Some("exact"));
    assert_eq!(grade_of(&run, "_linked").as_deref(), Some("reloc"));
    assert_eq!(grade_of(&run, "_off").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_unlisted"), None);
    assert_eq!(run.json["functions"], 3, "{}", run.json);
}

/// ADDON-30: without the key the built-in reader refuses the same map, naming the file.
#[test]
fn addon_30_built_in_reader_refuses_format_without_hook() {
    let world = linked_world(COMMA_MAP, &linked_built());

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(error(&run).contains("symbols.txt"), "{}", error(&run));
}

/// ADDON-30: the add-on is passed the map's path and its bytes.
#[test]
fn addon_30_add_on_gets_path_and_bytes() {
    let world = symbols_world(
        SPLAT_MAP,
        r#"function symbols(input)
             assert(input.path == "reference/symbols.txt", "path " .. tostring(input.path))
             assert(input.bytes:sub(1, 10) == "// symbols", "bytes")
             return { { name = "_exact", address = 0x100000, size = 8 } }
           end"#,
    );

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 0, "{} {}", run.json, run.stderr);
    assert_eq!(grades(&run), [("_exact".to_owned(), "exact".to_owned())]);
}

/// ADDON-30: the map of the hook replaces the built-in one, so a name only the file holds is unknown.
#[test]
fn addon_30_list_replaces_map_file_entries() {
    let world = returning("{ { name = '_exact', address = 0x100000, size = 8 } }");

    let run = world.rbit(&["score"]);

    assert_eq!(run.json["functions"], 1, "{} {}", run.json, run.stderr);
    assert_eq!(grade_of(&run, "_linked"), None);
}

/// ADDON-30: a missing size takes the built function's length.
#[test]
fn addon_30_absent_size_takes_built_length() {
    let world = returning("{ { name = '_exact', address = 0x100000, kind = 'func' } }");

    let run = world.rbit(&["score"]);

    assert_eq!(grade_of(&run, "_exact").as_deref(), Some("exact"));
}

/// ADDON-30: a hook id outside `toolchain.tools` is refused by name.
#[test]
fn addon_30_symbols_outside_toolchain_tools_is_refused() {
    let world = linked_world(SPLAT_MAP, &linked_built());
    let text = fs::read_to_string(world.project().join("reprobit.toml")).expect("project file");
    world.edit(
        "reprobit.toml",
        &format!("{text}\n[hooks]\nsymbols = \"nope\"\n"),
    );

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("nope") && error(&run).contains("toolchain.tools"),
        "{}",
        error(&run)
    );
}

/// ADDON-31: each malformed list is refused, naming the add-on and grading nothing.
#[test]
fn addon_31_malformed_list_is_refused_naming_add_on() {
    let cases = [
        ("no name", "{ { address = 16 } }", "name"),
        ("empty name", "{ { name = '', address = 16 } }", "name"),
        (
            "name not a string",
            "{ { name = 7, address = 16 } }",
            "name",
        ),
        ("no address", "{ { name = '_f' } }", "address"),
        (
            "string address",
            "{ { name = '_f', address = '0x10' } }",
            "address",
        ),
        (
            "fractional address",
            "{ { name = '_f', address = 1.5 } }",
            "address",
        ),
        (
            "negative address",
            "{ { name = '_f', address = -16 } }",
            "address",
        ),
        (
            "bad size",
            "{ { name = '_f', address = 16, size = 'big' } }",
            "size",
        ),
        (
            "bad kind",
            "{ { name = '_f', address = 16, kind = 3 } }",
            "kind",
        ),
        (
            "duplicate at other address",
            "{ { name = '_f', address = 16 }, { name = '_f', address = 32 } }",
            "_f",
        ),
        ("not a list", "'text'", "list"),
        ("entry not a table", "{ 'text' }", "entry"),
    ];
    for (what, entries, mentions) in cases {
        let run = returning(entries).rbit(&["score"]);

        assert_ne!(run.code, 0, "{what}: {} {}", run.json, run.stderr);
        assert!(
            error(&run).contains("fake-addon") && error(&run).contains(mentions),
            "{what}: {}",
            error(&run)
        );
        assert!(run.json.get("symbols").is_none(), "{what}: {}", run.json);
    }
}

/// ADDON-31: two entries with one name at one address are one symbol.
#[test]
fn addon_31_duplicate_at_same_address_is_one_symbol() {
    let world = returning(
        "{ { name = '_exact', address = 0x100000, size = 8 }, \
           { name = '_exact', address = 0x100000, size = 8 } }",
    );

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 0, "{} {}", run.json, run.stderr);
    assert_eq!(grades(&run), [("_exact".to_owned(), "exact".to_owned())]);
}

/// ADDON-31: an add-on that errors fails the run naming it.
#[test]
fn addon_31_failing_add_on_fails_run_naming_it() {
    let world = symbols_world(SPLAT_MAP, "function symbols(input) error('boom') end");

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("fake-addon") && error(&run).contains("boom"),
        "{}",
        error(&run)
    );
}

/// The catalog add-on `splat-symbols`, as the repository ships it.
const SPLAT_SYMBOLS: &str = include_str!("../../../../catalog/addons/splat-symbols/init.lua");

/// The functions of `linked_world`, in splat's syntax with every feature the reader skips or
/// reads: attributes of other names, a decimal address, comment lines and blank lines.
const RICH_MAP: &str = "# symbols\n\
    _exact = 0x100000; // type:func size:0x8 rom:0x1000 segment:main\n\
    \n\
    // a comment\n\
    _linked = 1048584; // size:8 defined:True\n\
    _off = 0x100010; // type:func size:0x8\n";

/// ADDON-32: the add-on gives the symbols the built-in reader gives for the same file.
#[test]
fn addon_32_splat_symbols_grades_as_built_in_reader() {
    let built_in = linked_world(RICH_MAP, &linked_built()).rbit(&["score"]);
    let hooked = symbols_world(RICH_MAP, SPLAT_SYMBOLS).rbit(&["score"]);

    assert_eq!(built_in.code, 1, "{} {}", built_in.json, built_in.stderr);
    assert_eq!(hooked.code, 1, "{} {}", hooked.json, hooked.stderr);
    assert_eq!(built_in.json["functions"], 3, "{}", built_in.json);
    assert_eq!(built_in.json["symbols"], hooked.json["symbols"]);
    assert_eq!(grade_of(&hooked, "_linked").as_deref(), Some("reloc"));
}

/// ADDON-32: the score fixture's own map reads the same way.
#[test]
fn addon_32_splat_symbols_reads_score_fixture_map() {
    let built_in = linked_world(SPLAT_MAP, &linked_built()).rbit(&["score"]);
    let hooked = symbols_world(SPLAT_MAP, SPLAT_SYMBOLS).rbit(&["score"]);

    assert_eq!(built_in.json["symbols"], hooked.json["symbols"]);
    assert_eq!(hooked.json["functions"], 3, "{}", hooked.json);
}

/// ADDON-32: a line outside splat's syntax fails the add-on, naming the line.
#[test]
fn addon_32_splat_symbols_refuses_line_without_equals() {
    let world = symbols_world(
        "_exact = 0x100000; // size:0x8\n_oops 0x100008\n",
        SPLAT_SYMBOLS,
    );

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(
        error(&run).contains("fake-addon") && error(&run).contains("line 2"),
        "{}",
        error(&run)
    );
}

/// The catalog add-on `nm-symbols`, as the repository ships it.
const NM_SYMBOLS: &str = include_str!("../../../../catalog/addons/nm-symbols/init.lua");

/// `nm` output over the functions of `linked_world`, with a data symbol and an undefined one.
const NM_MAP: &str = "0000000000100000 T _exact\n\
    0000000000100008 T _linked\n\
    0000000000100010 t _off\n\
    0000000000200000 D _data\n\
    \x20                U _extern\n";

/// ADDON-33: a project that names the add-on scores over a listing the built-in reader refuses.
#[test]
fn addon_33_nm_symbols_scores_listing_built_in_refuses() {
    let world = symbols_world(NM_MAP, NM_SYMBOLS);

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(grade_of(&run, "_exact").as_deref(), Some("exact"));
    assert_eq!(grade_of(&run, "_linked").as_deref(), Some("reloc"));
    assert_eq!(grade_of(&run, "_off").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_data"), None);
    assert_eq!(run.json["functions"], 3, "{}", run.json);
}

/// ADDON-33: the same listing without the hook is refused, naming the map file.
#[test]
fn addon_33_built_in_reader_refuses_nm_listing() {
    let world = linked_world(NM_MAP, &linked_built());

    let run = world.rbit(&["score"]);

    assert_ne!(run.code, 0, "{} {}", run.json, run.stderr);
    assert!(error(&run).contains("symbols.txt"), "{}", error(&run));
}

/// ADDON-33: the catalog pins the add-on's script.
#[test]
fn addon_33_catalog_pins_nm_symbols_script() {
    let catalog = include_str!("../../../../catalog/tools.toml");
    let sha = hex::encode(Sha256::digest(NM_SYMBOLS.as_bytes()));

    let entry = catalog
        .split("[tools.\"nm-symbols\"]")
        .nth(1)
        .expect("catalog entry");

    assert!(entry.contains(&format!("\"init.lua\" = \"{sha}\"")));
}

/// ADDON-32: the catalog pins the add-on's script.
#[test]
fn addon_32_catalog_pins_splat_symbols_script() {
    let catalog = include_str!("../../../../catalog/tools.toml");
    let sha = hex::encode(Sha256::digest(SPLAT_SYMBOLS.as_bytes()));

    let entry = catalog
        .split("[tools.\"splat-symbols\"]")
        .nth(1)
        .expect("catalog entry");

    assert!(entry.contains(&format!("\"init.lua\" = \"{sha}\"")));
}
