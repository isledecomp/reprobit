//! Per-function grades: exact, reloc, different, and missing, with the
//! progress totals. The objects are built here, so no compiler is needed.

use std::fs;

use object::{
    Architecture, BinaryFormat, Endianness, RelocationFlags, SectionKind, SymbolFlags, SymbolKind,
    SymbolScope, pe, write,
};

use serde_json::Value;

use super::{Run, World, succeeds};

/// `mov eax, [addr]; ret`, with `addr` relocated at offset 1.
pub(crate) const LOAD: &[u8] = &[0xa1, 0, 0, 0, 0, 0xc3];
/// `xor eax, eax; ret`
pub(crate) const ZERO: &[u8] = &[0x31, 0xc0, 0xc3];
/// `mov eax, 1; ret`
pub(crate) const ONE: &[u8] = &[0xb8, 1, 0, 0, 0, 0xc3];
/// `mov eax, 2; ret`
pub(crate) const TWO: &[u8] = &[0xb8, 2, 0, 0, 0, 0xc3];

/// A COFF i386 object of `(name, code, symbol its offset 1 loads)` functions.
pub(crate) fn object(functions: &[(&str, &[u8], Option<&str>)]) -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Coff, Architecture::I386, Endianness::Little);
    object.set_mangling(write::Mangling::None);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    for (name, code, loads) in functions {
        let value = object.append_section_data(text, code, 1);
        object.add_symbol(write::Symbol {
            name: name.as_bytes().to_vec(),
            value,
            size: code.len() as u64,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Section(text),
            flags: SymbolFlags::None,
        });
        if let Some(target) = loads {
            let symbol = object.add_symbol(write::Symbol {
                name: target.as_bytes().to_vec(),
                value: 0,
                size: 0,
                kind: SymbolKind::Data,
                scope: SymbolScope::Linkage,
                weak: false,
                section: write::SymbolSection::Undefined,
                flags: SymbolFlags::None,
            });
            object
                .add_relocation(
                    text,
                    write::Relocation {
                        offset: value + 1,
                        symbol,
                        addend: 0,
                        flags: RelocationFlags::Coff {
                            typ: pe::IMAGE_REL_I386_DIR32,
                        },
                    },
                )
                .expect("relocation");
        }
    }
    object.write().expect("object")
}

fn score(world: &World, reference: &[u8], built: &[u8], extra: &[&str]) -> Run {
    fs::write(world.project().join("reference.obj"), reference).expect("reference");
    fs::write(world.project().join("built.obj"), built).expect("built");
    let mut args = vec!["score", "reference.obj", "built.obj"];
    args.extend(extra);
    world.rbit(&args)
}

pub(crate) fn grades(run: &Run) -> Vec<(String, String)> {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .map(|item| {
            (
                item["name"].as_str().unwrap_or_default().to_owned(),
                item["grade"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn score_grades_each_function_and_counts_progress() {
    let world = World::new();
    let reference = object(&[
        ("_same", LOAD, Some("_global")),
        ("_literal", LOAD, Some("$SG100")),
        ("_changed", ONE, None),
        ("_gone", ZERO, None),
    ]);
    let built = object(&[
        ("_same", LOAD, Some("_global")),
        ("_literal", LOAD, Some("$SG7")),
        ("_changed", TWO, None),
    ]);
    let run = score(&world, &reference, &built, &[]);
    assert_eq!(run.code, 1, "a difference fails the run: {}", run.stderr);
    assert_eq!(
        grades(&run),
        [
            ("_same", "exact"),
            ("_literal", "reloc"),
            ("_changed", "different"),
            ("_gone", "missing"),
        ]
        .map(|(name, grade)| (name.to_owned(), grade.to_owned()))
    );
    assert_eq!(
        (
            &run.json["functions"],
            &run.json["exact"],
            &run.json["reloc"],
            &run.json["different"],
            &run.json["missing"],
            &run.json["matched_percent"],
        ),
        (
            &4.into(),
            &1.into(),
            &1.into(),
            &1.into(),
            &1.into(),
            &50.0.into()
        )
    );
    let changed = &run.json["symbols"][2]["matching_percent"];
    assert!(
        changed
            .as_f64()
            .is_some_and(|value| value > 0.0 && value < 100.0),
        "{changed}"
    );
}

#[test]
fn score_passes_when_named_functions_match_and_rejects_unknown_ones() {
    let world = World::new();
    let reference = object(&[("_a", ZERO, None), ("_b", ONE, None)]);
    let built = object(&[("_a", ZERO, None), ("_b", ZERO, None)]);
    let run = score(&world, &reference, &built, &["--symbol", "_a"]);
    assert_eq!(succeeds(&run)["matched_percent"], 100.0);
    assert_eq!(grades(&run), [("_a".to_owned(), "exact".to_owned())]);

    let unknown = score(&world, &reference, &built, &["--symbol", "_nope"]);
    assert_eq!(unknown.code, 2, "{}", unknown.json);
    assert!(
        unknown.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("_nope")),
        "{}",
        unknown.json
    );
}

pub(crate) const UNIT_PROJECT: &str = r#"
name = "units"

[toolchain]
compiler = "fake-cc"

[[step]]
id = "compile.main"
program = "cc"
args = ["${SOURCE}/main.c", "obj/main.obj"]
inputs = ["source/main.c"]
outputs = ["obj/main.obj"]
reference-object = "reference/main.obj"
"#;

/// A project whose one step "compiles" `built` and names `reference` as its original.
pub(crate) fn unit_world(reference: &[u8], built: &[u8]) -> World {
    let world = World::new();
    world.edit("reprobit.toml", UNIT_PROJECT);
    fs::write(world.project().join("main.c"), built).expect("source");
    fs::write(world.project().join("reference/main.obj"), reference).expect("reference");
    world
}

#[test]
fn score_with_no_objects_grades_every_unit_of_project() {
    let reference = object(&[("_kept", ZERO, None), ("_changed", ONE, None)]);
    let world = unit_world(
        &reference,
        &object(&[("_kept", ZERO, None), ("_changed", TWO, None)]),
    );

    let unbuilt = world.rbit(&["score"]);
    assert_eq!(unbuilt.code, 1, "{}", unbuilt.stderr);
    assert_eq!(
        (&unbuilt.json["functions"], &unbuilt.json["missing"]),
        (&2.into(), &2.into())
    );

    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    let built = world.rbit(&["score"]);
    assert_eq!(built.code, 1, "{}", built.stderr);
    assert_eq!(
        grades(&built),
        [("_kept", "exact"), ("_changed", "different")]
            .map(|(name, grade)| (name.to_owned(), grade.to_owned()))
    );
    assert_eq!(built.json["symbols"][0]["unit"], "compile.main");
    assert_eq!(built.json["matched_percent"], 50.0);

    let one = succeeds(&world.rbit(&["score", "--symbol", "_kept"])).clone();
    assert_eq!((&one["functions"], &one["exact"]), (&1.into(), &1.into()));
}

/// SCORE-5: a lone directory argument scores the project there, like `--dir`.
#[test]
fn score_5_directory_names_project() {
    let world = unit_world(
        &object(&[("_kept", ZERO, None), ("_changed", ONE, None)]),
        &object(&[("_kept", ZERO, None), ("_changed", TWO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    let dir = world.project().display().to_string();

    let positional = world.rbit(&["score", &dir]);
    let flag = world.rbit(&["score", "--dir", &dir]);

    assert_eq!(positional.code, 1, "{}", positional.stderr);
    assert_eq!(grades(&positional), grades(&flag));
    assert_eq!(
        grades(&positional),
        [("_kept", "exact"), ("_changed", "different")]
            .map(|(name, grade)| (name.to_owned(), grade.to_owned()))
    );
}

/// SCORE-6: after `rbit verify` rebuilds a unit, the score grades that newer object.
#[test]
fn score_6_newest_build_is_graded() {
    let reference = object(&[("_f", ONE, None)]);
    let world = unit_world(&reference, &object(&[("_f", TWO, None)]));
    world.edit(
        "reprobit.toml",
        &format!(
            "{UNIT_PROJECT}\n[[target]]\nid = \"main\"\nartifact = \"obj/main.obj\"\nreference = \"reference/main.obj\"\n"
        ),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    fs::write(world.project().join("main.c"), &reference).expect("source");
    succeeds(&world.rbit(&["verify"]));

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 0, "{}", run.json);
    assert_eq!(grades(&run), [("_f".to_owned(), "exact".to_owned())]);
}

/// A built project whose `_kept` matches and `_changed` differs, scored once so that
/// `_kept` is recorded; then `_kept` is changed and rebuilt.
fn regressed_world() -> World {
    let reference = object(&[("_kept", ZERO, None), ("_changed", ONE, None)]);
    let world = unit_world(
        &reference,
        &object(&[("_kept", ZERO, None), ("_changed", TWO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    let first = world.rbit(&["score"]);
    assert_eq!(first.json["regressed"], 0, "{}", first.json);
    fs::write(
        world.project().join("main.c"),
        object(&[("_kept", ONE, None), ("_changed", TWO, None)]),
    )
    .expect("source");
    succeeds(&world.rbit(&["build"]));
    world
}

fn regressed(run: &Run) -> Vec<String> {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .filter(|item| item["regressed"] == true)
        .filter_map(|item| item["name"].as_str().map(str::to_owned))
        .collect()
}

/// SCORE-1: a function that matched in an earlier score and no longer does is regressed.
#[test]
fn score_names_function_that_matched_before_as_regressed() {
    let world = regressed_world();
    let run = world.rbit(&["score"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(run.json["regressed"], 1, "{}", run.json);
    assert_eq!(regressed(&run), ["_kept"]);
}

/// SCORE-2: `--regressions` passes on unfinished work and fails on a regression.
#[test]
fn score_regressions_fails_only_when_match_was_lost() {
    let reference = object(&[("_kept", ZERO, None), ("_changed", ONE, None)]);
    let world = unit_world(
        &reference,
        &object(&[("_kept", ZERO, None), ("_changed", TWO, None)]),
    );
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    assert_eq!(world.rbit(&["score"]).code, 1);
    let unfinished = world.rbit(&["score", "--regressions"]);
    assert_eq!(unfinished.code, 0, "{}", unfinished.json);

    let world = regressed_world();
    let lost = world.rbit(&["score", "--regressions"]);
    assert_eq!(lost.code, 1, "{}", lost.json);
    assert_eq!(regressed(&lost), ["_kept"]);
}

/// SCORE-3: `--forget` drops the regressed function, so the next score reports none.
#[test]
fn score_forget_drops_regressed_function_from_record() {
    let world = regressed_world();
    world.rbit(&["score", "--forget"]);
    let after = world.rbit(&["score", "--regressions"]);
    assert_eq!(after.code, 0, "{}", after.json);
    assert_eq!(after.json["regressed"], 0);
    assert_eq!(regressed(&after), Vec::<String>::new());
}

#[test]
fn objdiff_config_points_at_each_unit_and_build_command_works() {
    let reference = object(&[("_f", ZERO, None)]);
    let world = unit_world(&reference, &reference);
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["objdiff"]));
    let config: Value = serde_json::from_slice(
        &fs::read(world.project().join("objdiff.json")).expect("objdiff.json"),
    )
    .expect("objdiff.json is JSON");
    let unit = &config["units"][0];
    assert_eq!(
        (
            &unit["name"],
            &unit["target_path"],
            &unit["metadata"]["source_path"]
        ),
        (
            &"compile.main".into(),
            &"reference/main.obj".into(),
            &"main.c".into()
        )
    );
    let base = unit["base_path"].as_str().expect("base_path").to_owned();

    // objdiff runs `custom_make custom_args… base_path` in the project.
    let mut args: Vec<String> = config["custom_args"]
        .as_array()
        .expect("custom_args")
        .iter()
        .filter_map(|arg| arg.as_str().map(str::to_owned))
        .collect();
    assert_eq!(config["custom_make"], "rbit");
    args.push(base.clone());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    succeeds(&world.rbit(&refs));
    assert_eq!(
        fs::read(world.project().join(&base)).expect("built object"),
        reference
    );
    assert_eq!(
        world
            .rbit(&["build", "--object", "elsewhere/main.obj"])
            .code,
        2
    );
}

/// `mov ecx, 1; ret`
const ONE_ECX: &[u8] = &[0xb9, 1, 0, 0, 0, 0xc3];
/// `mov eax, 1; xor ecx, ecx; ret`
const SET_CLEAR: &[u8] = &[0xb8, 1, 0, 0, 0, 0x31, 0xc9, 0xc3];
/// `xor ecx, ecx; mov eax, 1; ret`
const CLEAR_SET: &[u8] = &[0x31, 0xc9, 0xb8, 1, 0, 0, 0, 0xc3];

fn distances(run: &Run) -> Vec<(String, Value, Value)> {
    run.json["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .map(|item| {
            (
                item["name"].as_str().expect("name").to_owned(),
                item["distance"].clone(),
                item["max_distance"].clone(),
            )
        })
        .collect()
}

/// SCORE-4: each graded function carries its instruction distance and the distance of an empty one.
#[test]
fn score_4_distance_weighs_each_instruction_edit() {
    let world = World::new();
    let reference = object(&[
        ("_same", ZERO, None),
        ("_immediate", ONE, None),
        ("_register", ONE, None),
        ("_moved", SET_CLEAR, None),
        ("_gone", ONE, None),
    ]);
    let built = object(&[
        ("_same", ZERO, None),
        ("_immediate", TWO, None),
        ("_register", ONE_ECX, None),
        ("_moved", CLEAR_SET, None),
    ]);
    let run = score(&world, &reference, &built, &[]);
    assert_eq!(
        distances(&run),
        [
            ("_same", 0, 200),
            ("_immediate", 1, 200),
            ("_register", 5, 200),
            ("_moved", 60, 300),
            ("_gone", 200, 200),
        ]
        .map(|(name, distance, max)| (name.to_owned(), distance.into(), max.into())),
        "{}",
        run.json
    );
}

/// A little-endian MIPS ELF object of `(name, code, jal target)` functions; a target makes
/// the first word's 26-bit jump field a relocation against that symbol.
pub(crate) fn mips_object(functions: &[(&str, &[u8], Option<&str>)]) -> Vec<u8> {
    let functions: Vec<_> = functions
        .iter()
        .map(|(name, code, target)| {
            (
                *name,
                *code,
                target.map(|target| (target, object::elf::R_MIPS_26)),
            )
        })
        .collect();
    mips_object_with(&functions)
}

/// `(name, code, (target symbol, relocation type) of the first word)`.
pub(crate) type MipsFunction<'a> = (
    &'a str,
    &'a [u8],
    Option<(&'a str, object::elf::RelocationType)>,
);

/// Like [`mips_object`], with the relocation type of each target given.
pub(crate) fn mips_object_with(functions: &[MipsFunction<'_>]) -> Vec<u8> {
    mips_object_in(Architecture::Mips, Endianness::Little, functions)
}

/// Like [`mips_object_with`], plus the file-local data symbols `(name, bytes)`; a function
/// whose relocation target is one of their names is relocated against that symbol.
pub(crate) fn mips_object_data(functions: &[MipsFunction<'_>], data: &[(&str, &[u8])]) -> Vec<u8> {
    mips_object_full(Architecture::Mips, Endianness::Little, functions, data)
}

/// Like [`mips_object_with`], for the given MIPS architecture and byte order; `code` is
/// already in that order.
fn mips_object_in(
    architecture: Architecture,
    endian: Endianness,
    functions: &[MipsFunction<'_>],
) -> Vec<u8> {
    mips_object_full(architecture, endian, functions, &[])
}

fn mips_object_full(
    architecture: Architecture,
    endian: Endianness,
    functions: &[MipsFunction<'_>],
    data: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Elf, architecture, endian);
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    let section = object.add_section(Vec::new(), b".data".to_vec(), SectionKind::Data);
    let locals: Vec<(&str, write::SymbolId)> = data
        .iter()
        .map(|(name, bytes)| {
            let value = object.append_section_data(section, bytes, 4);
            let symbol = object.add_symbol(write::Symbol {
                name: name.as_bytes().to_vec(),
                value,
                size: bytes.len() as u64,
                kind: SymbolKind::Data,
                scope: SymbolScope::Compilation,
                weak: false,
                section: write::SymbolSection::Section(section),
                flags: SymbolFlags::None,
            });
            (*name, symbol)
        })
        .collect();
    for (name, code, target) in functions {
        let value = object.append_section_data(text, code, 4);
        object.add_symbol(write::Symbol {
            name: name.as_bytes().to_vec(),
            value,
            size: code.len() as u64,
            kind: SymbolKind::Text,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Section(text),
            flags: SymbolFlags::None,
        });
        if let Some((target, r_type)) = target {
            let symbol = locals
                .iter()
                .find_map(|(local, symbol)| (local == target).then_some(*symbol))
                .unwrap_or_else(|| {
                    object.add_symbol(write::Symbol {
                        name: target.as_bytes().to_vec(),
                        value: 0,
                        size: 0,
                        kind: SymbolKind::Text,
                        scope: SymbolScope::Linkage,
                        weak: false,
                        section: write::SymbolSection::Undefined,
                        flags: SymbolFlags::None,
                    })
                });
            object
                .add_relocation(
                    text,
                    write::Relocation {
                        offset: value,
                        symbol,
                        addend: 0,
                        flags: RelocationFlags::Elf { r_type: *r_type },
                    },
                )
                .expect("relocation");
        }
    }
    object.write().expect("object")
}

/// Where the linked image's one loadable segment starts in memory.
const IMAGE_BASE: u32 = 0x0010_0000;

/// A little-endian MIPS ELF executable: no section headers, one `PT_LOAD` at `IMAGE_BASE`.
pub(crate) fn linked_image(code: &[u8]) -> Vec<u8> {
    let length = u32::try_from(code.len()).expect("small code");
    let mut image = Vec::new();
    image.extend([0x7f, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    image.extend(2u16.to_le_bytes()); // ET_EXEC
    image.extend(8u16.to_le_bytes()); // EM_MIPS
    image.extend(1u32.to_le_bytes()); // version
    image.extend(IMAGE_BASE.to_le_bytes()); // entry
    image.extend(52u32.to_le_bytes()); // phoff
    image.extend(0u32.to_le_bytes()); // shoff
    image.extend(0u32.to_le_bytes()); // flags
    for half in [52u16, 32, 1, 0, 0, 0] {
        image.extend(half.to_le_bytes()); // ehsize, phentsize, phnum, shentsize, shnum, shstrndx
    }
    for word in [1, 0x80, IMAGE_BASE, IMAGE_BASE, length, length, 5, 4] {
        image.extend(u32::to_le_bytes(word)); // PT_LOAD, offset, vaddr, paddr, filesz, memsz, R+X, align
    }
    image.resize(0x80, 0);
    image.extend(code);
    image
}

/// `jr ra; nop`
pub(crate) const RETURN: &[u8] = &[0x08, 0x00, 0xe0, 0x03, 0, 0, 0, 0];
/// `jal 0; nop`, the target to be relocated
const CALL_OBJECT: &[u8] = &[0, 0, 0, 0x0c, 0, 0, 0, 0];
/// `jal 0x100000; nop`, as the linker patched it
const CALL_LINKED: &[u8] = &[0, 0x04, 0, 0x0c, 0, 0, 0, 0];
/// `addiu v0, zero, 1; nop`
pub(crate) const SET_ONE: &[u8] = &[1, 0, 2, 0x24, 0, 0, 0, 0];
/// `addiu v0, zero, 2; nop`
pub(crate) const SET_TWO: &[u8] = &[2, 0, 2, 0x24, 0, 0, 0, 0];

pub(crate) const LINKED_PROJECT: &str = r#"
name = "linked"

[toolchain]
compiler = "fake-cc"

[[step]]
id = "compile.main"
program = "cc"
args = ["${SOURCE}/main.c", "obj/main.o"]
inputs = ["source/main.c"]
outputs = ["obj/main.o"]
reference-binary = "reference/game.elf"
reference-symbols = "reference/symbols.txt"
"#;

/// The reference image: `_exact`, `_linked`, `_off` laid out at 8-byte steps.
fn linked_reference() -> Vec<u8> {
    linked_image(&[RETURN, CALL_LINKED, SET_TWO].concat())
}

pub(crate) const SPLAT_MAP: &str = "// symbols\n_exact = 0x100000; // size:0x8\n_linked = 0x100008; // type:func size:0x8\n\n_off = 0x100010; // size:0x8\n";
const PLAIN_MAP: &str = "# symbols\n00100000 8 _exact\n0x100008 0x8 _linked\n100010 8 _off\n";

/// A project whose step "compiles" `built` and names the linked image and `map`.
pub(crate) fn linked_world(map: &str, built: &[u8]) -> World {
    let world = World::new();
    world.edit("reprobit.toml", LINKED_PROJECT);
    fs::write(world.project().join("main.c"), built).expect("source");
    fs::write(
        world.project().join("reference/game.elf"),
        linked_reference(),
    )
    .expect("image");
    world.edit("reference/symbols.txt", map);
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    world
}

pub(crate) fn linked_built() -> Vec<u8> {
    mips_object(&[
        ("_exact", RETURN, None),
        ("_linked", CALL_OBJECT, Some("_callee")),
        ("_off", SET_ONE, None),
        ("_unlisted", RETURN, None),
    ])
}

pub(crate) fn grade_of(run: &Run, name: &str) -> Option<String> {
    grades(run)
        .into_iter()
        .find(|(function, _)| function == name)
        .map(|(_, grade)| grade)
}

/// SCORE-7: functions are carved from the linked image and graded with relocations masked.
#[test]
fn score_7_functions_are_carved_from_linked_binary() {
    let world = linked_world(SPLAT_MAP, &linked_built());

    let run = world.rbit(&["score"]);

    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(grade_of(&run, "_exact").as_deref(), Some("exact"));
    assert_eq!(grade_of(&run, "_linked").as_deref(), Some("reloc"));
    assert_eq!(grade_of(&run, "_off").as_deref(), Some("different"));
    assert_eq!(
        grade_of(&run, "_unlisted"),
        None,
        "a function the map omits"
    );
    assert_eq!(run.json["functions"], 3, "{}", run.json);
    let off = run.json["symbols"]
        .as_array()
        .and_then(|symbols| symbols.iter().find(|item| item["name"] == "_off"))
        .expect("_off");
    assert_eq!(off["reference_size"], 8);
}

/// `lw v0, 0(a0)` and `sw v0, 0(a0)` (little-endian), the offset to be relocated.
pub(crate) const LOAD_WORD: &[u8] = &[0, 0, 0x82, 0x8c];
pub(crate) const STORE_WORD: &[u8] = &[0, 0, 0x82, 0xac];
/// The same, as the linker patched the offset to 0x1234.
pub(crate) const LOAD_WORD_LINKED: &[u8] = &[0x34, 0x12, 0x82, 0x8c];
/// `j 0`, the target to be relocated.
const JUMP_OBJECT: &[u8] = &[0, 0, 0, 0x08];

/// SCORE-11: only the relocated field of a MIPS instruction is masked; its opcode compares.
#[test]
fn score_11_mips_opcode_difference_is_mismatch() {
    let world = World::new();
    let reference = mips_object_with(&[
        (
            "_jump",
            CALL_OBJECT,
            Some(("_callee", object::elf::R_MIPS_26)),
        ),
        (
            "_word",
            LOAD_WORD,
            Some(("_data", object::elf::R_MIPS_LO16)),
        ),
        (
            "_field",
            LOAD_WORD,
            Some(("_data", object::elf::R_MIPS_LO16)),
        ),
    ]);
    let built = mips_object_with(&[
        (
            "_jump",
            JUMP_OBJECT,
            Some(("_callee", object::elf::R_MIPS_26)),
        ),
        (
            "_word",
            STORE_WORD,
            Some(("_data", object::elf::R_MIPS_LO16)),
        ),
        (
            "_field",
            LOAD_WORD_LINKED,
            Some(("_data", object::elf::R_MIPS_LO16)),
        ),
    ]);

    let run = score(&world, &reference, &built, &[]);

    assert_eq!(grade_of(&run, "_jump").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_word").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_field").as_deref(), Some("reloc"));
}

/// SCORE-11: a big-endian MIPS instruction is masked in its relocated field too.
#[test]
fn score_11_big_endian_mips_opcode_difference_is_mismatch() {
    let world = World::new();
    let swap = |code: &[u8]| -> Vec<u8> {
        code.chunks(4)
            .flat_map(|w| w.iter().rev().copied())
            .collect()
    };
    let (call, jump, load, store, linked) = (
        swap(CALL_OBJECT),
        swap(JUMP_OBJECT),
        swap(LOAD_WORD),
        swap(STORE_WORD),
        swap(LOAD_WORD_LINKED),
    );
    let run = score(
        &world,
        &relocated_trio(Architecture::Mips, Endianness::Big, &call, &load, &load),
        &relocated_trio(Architecture::Mips, Endianness::Big, &jump, &store, &linked),
        &[],
    );

    assert_eq!(grade_of(&run, "_jump").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_word").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_field").as_deref(), Some("reloc"));
}

/// SCORE-11: a 64-bit MIPS object is masked in its relocated field too.
#[test]
fn score_11_mips64_opcode_difference_is_mismatch() {
    let world = World::new();
    let object = |jumped, word, field| {
        relocated_trio(
            Architecture::Mips64,
            Endianness::Little,
            jumped,
            word,
            field,
        )
    };

    let run = score(
        &world,
        &object(CALL_OBJECT, LOAD_WORD, LOAD_WORD),
        &object(JUMP_OBJECT, STORE_WORD, LOAD_WORD_LINKED),
        &[],
    );

    assert_eq!(grade_of(&run, "_jump").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_word").as_deref(), Some("different"));
    assert_eq!(grade_of(&run, "_field").as_deref(), Some("reloc"));
}

/// `_jump` with a `R_MIPS_26` call, and `_word` and `_field` with `R_MIPS_LO16` loads.
fn relocated_trio(
    architecture: Architecture,
    endian: Endianness,
    jumped: &[u8],
    word: &[u8],
    field: &[u8],
) -> Vec<u8> {
    mips_object_in(
        architecture,
        endian,
        &[
            ("_jump", jumped, Some(("_callee", object::elf::R_MIPS_26))),
            ("_word", word, Some(("_data", object::elf::R_MIPS_LO16))),
            ("_field", field, Some(("_data", object::elf::R_MIPS_LO16))),
        ],
    )
}

/// SCORE-8: both map formats name the same functions.
#[test]
fn score_8_both_symbol_map_formats_grade_alike() {
    let splat = grades(&linked_world(SPLAT_MAP, &linked_built()).rbit(&["score"]));
    let plain = grades(&linked_world(PLAIN_MAP, &linked_built()).rbit(&["score"]));

    assert_eq!(splat.len(), 3, "{splat:?}");
    assert_eq!(splat, plain);
}

/// SCORE-8: a splat line without a size carves the built function's length.
#[test]
fn score_8_missing_size_carves_built_length() {
    let world = linked_world("_linked = 0x100008;\n", &linked_built());

    let run = world.rbit(&["score"]);

    assert_eq!(
        grade_of(&run, "_linked").as_deref(),
        Some("reloc"),
        "{}",
        run.stderr
    );
}

/// SCORE-9: a linked-binary function that matched and then changed is regressed.
#[test]
fn score_9_linked_score_feeds_regression_gate() {
    let world = linked_world(SPLAT_MAP, &linked_built());
    let first = world.rbit(&["score"]);
    assert_eq!(first.json["regressed"], 0, "{}", first.json);
    fs::write(
        world.project().join("main.c"),
        mips_object(&[
            ("_exact", SET_ONE, None),
            ("_linked", CALL_OBJECT, Some("_callee")),
        ]),
    )
    .expect("source");
    succeeds(&world.rbit(&["build"]));

    let run = world.rbit(&["score", "--regressions"]);

    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(regressed(&run), ["_exact"]);
}

/// SCORE-10: a linked reference needs its map and excludes an object reference.
#[test]
fn score_10_linked_reference_needs_map() {
    for (name, project) in [
        (
            "no map",
            LINKED_PROJECT.replace("reference-symbols = \"reference/symbols.txt\"\n", ""),
        ),
        (
            "both references",
            format!("{LINKED_PROJECT}reference-object = \"reference/main.obj\"\n"),
        ),
    ] {
        let world = World::new();
        world.edit("reprobit.toml", &project);

        let run = world.rbit(&["score"]);

        assert_ne!(run.code, 0, "{name}");
        assert!(
            run.stderr.contains("compile.main") || run.json.to_string().contains("compile.main"),
            "{name}: {} {}",
            run.stderr,
            run.json
        );
    }
}

/// SCORE-13: `rbit progress` lists each unit's matched and total functions from the latest
/// project-wide score, and says so when none was recorded.
#[test]
fn score_13_progress_shows_latest_score() {
    let reference = object(&[
        ("_kept", ZERO, None),
        ("_same", ONE, None),
        ("_changed", ONE, None),
    ]);
    let world = unit_world(
        &reference,
        &object(&[
            ("_kept", ZERO, None),
            ("_same", ONE, None),
            ("_changed", TWO, None),
        ]),
    );

    let unscored = world.rbit(&["progress"]);
    assert_eq!(unscored.code, 0, "{}", unscored.stderr);
    assert_eq!(unscored.json["recorded"], false, "{}", unscored.json);
    assert_eq!(
        unscored.json["message"], "no score recorded yet; run `rbit score`",
        "{}",
        unscored.json
    );

    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    assert_eq!(world.rbit(&["score"]).code, 1);

    let shown = succeeds(&world.rbit(&["progress"])).clone();
    assert_eq!(shown["recorded"], true, "{shown}");
    assert_eq!(
        (
            &shown["units"][0]["unit"],
            &shown["units"][0]["matched"],
            &shown["units"][0]["total"]
        ),
        (&"compile.main".into(), &2.into(), &3.into()),
        "{shown}"
    );
    assert_eq!((&shown["matched"], &shown["total"]), (&2.into(), &3.into()));
}

/// Every file under `dir` with its length and modification time.
fn snapshot(dir: &std::path::Path) -> Vec<(std::path::PathBuf, u64, std::time::SystemTime)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).expect("dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let meta = fs::metadata(&path).expect("meta");
                files.push((path, meta.len(), meta.modified().expect("mtime")));
            }
        }
    }
    files.sort();
    files
}

/// SCORE-14: while another build holds the project lock, `rbit progress` returns at once
/// and changes nothing under the state directory.
#[test]
fn score_14_progress_ignores_build_lock() {
    let reference = object(&[("_kept", ZERO, None)]);
    let world = unit_world(&reference, &object(&[("_kept", ZERO, None)]));
    succeeds(&world.rbit(&["setup"]));
    succeeds(&world.rbit(&["build"]));
    succeeds(&world.rbit(&["score"]));

    let state = world.project().join(".reprobit");
    let lock = fs::File::options()
        .write(true)
        .open(state.join("lock"))
        .expect("lock file");
    lock.lock().expect("hold the lock");
    let before = snapshot(&state);

    let shown = succeeds(&world.rbit(&["progress"])).clone();

    assert_eq!(shown["matched"], 1, "{shown}");
    assert_eq!(snapshot(&state), before);
    drop(lock);
}
