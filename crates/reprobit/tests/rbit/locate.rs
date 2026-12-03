//! Finding original library objects inside a linked binary. The archive and the
//! "binary" are built here: a COFF object's `.text` stands in for linked code.

use std::fs;

use super::score::{
    LOAD, LOAD_WORD, LOAD_WORD_LINKED, ONE, STORE_WORD, TWO, ZERO, mips_object_with, object,
};
use object::{
    Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind, SymbolScope,
    write,
};

use super::{Run, World, succeeds};

/// A GNU `ar` archive of `(name, bytes)` members.
pub(crate) fn archive(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"!<arch>\n".to_vec();
    for (name, data) in members {
        let header = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            format!("{name}/"),
            0,
            0,
            0,
            644,
            data.len()
        );
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

/// A Microsoft `.lib` of `(name, bytes)` members: two empty linker members, then a `//`
/// table of NUL-ended names that every member names as `/<offset>`.
fn lib(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut names = Vec::new();
    let mut entries = vec![
        ("/".to_owned(), vec![0; 4]),
        ("/".to_owned(), vec![0; 8]),
        ("//".to_owned(), Vec::new()),
    ];
    for (name, data) in members {
        entries.push((format!("/{}", names.len()), data.clone()));
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    entries[2].1 = names;
    let mut out = b"!<arch>\n".to_vec();
    for (name, data) in entries {
        let header = format!(
            "{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            0,
            0,
            0,
            644,
            data.len()
        );
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&data);
        if data.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

/// Runs `rbit locate` on an image whose code is
/// `cc×4, _load (operand filled), _two, _zero, cc, _zero, cc`.
fn locate(extra: &[&str]) -> Run {
    let world = World::new();
    let filled: &[u8] = &[0xa1, 0x78, 0x56, 0x34, 0x12, 0xc3];
    let code = [&[0xcc; 4][..], filled, TWO, ZERO, &[0xcc], ZERO, &[0xcc]].concat();
    fs::write(
        world.project().join("image.obj"),
        object(&[("_image", &code, None)]),
    )
    .expect("image");
    let library = archive(&[
        (
            "a.obj",
            object(&[("_load", LOAD, Some("_global")), ("_two", TWO, None)]),
        ),
        ("b.obj", object(&[("_one", ONE, None)])),
        ("c.obj", object(&[("_zero", ZERO, None)])),
    ]);
    fs::write(world.project().join("sdk.a"), library).expect("library");
    let mut args = vec!["locate", "image.obj", "sdk.a"];
    args.extend(extra);
    world.rbit(&args)
}

fn function<'a>(run: &'a Run, member: &str, name: &str) -> &'a serde_json::Value {
    succeeds(run)["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|item| item["member"] == member)
        .and_then(|item| item["functions"].as_array())
        .and_then(|functions| functions.iter().find(|item| item["name"] == name))
        .unwrap_or_else(|| panic!("{member} {name} in {}", run.json))
}

fn linked(run: &Run, member: &str) -> bool {
    run.json["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|item| item["member"] == member)
        .is_some_and(|item| item["linked"] == true)
}

/// Runs `rbit locate` on an image of `code` and an archive of `(member, functions)`.
/// `(member, [(function, code, symbol its offset 1 loads)])`.
type Members<'a> = [(&'a str, &'a [(&'a str, &'a [u8], Option<&'a str>)])];

fn locate_in(code: &[u8], members: &Members<'_>) -> Run {
    locate_named(&[("_image", code, None)], &[members])
}

/// Runs `rbit locate` on an image of the named `image` functions, laid out in order, and
/// one archive per entry of `archives`, given in that order.
fn locate_named(image: &[(&str, &[u8], Option<&str>)], archives: &[&Members<'_>]) -> Run {
    let world = World::new();
    fs::write(world.project().join("image.obj"), object(image)).expect("image");
    let mut args = vec!["locate".to_owned(), "image.obj".to_owned()];
    for (index, members) in archives.iter().enumerate() {
        let members: Vec<(&str, Vec<u8>)> = members
            .iter()
            .map(|(name, functions)| (*name, object(functions)))
            .collect();
        let name = format!("sdk{index}.a");
        fs::write(world.project().join(&name), archive(&members)).expect("library");
        args.push(name);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    world.rbit(&args)
}

/// LOCATE-1: a function placed once is found at its address despite its filled relocation.
#[test]
fn locate_finds_function_placed_once_at_address() {
    let run = locate(&[]);
    let load = function(&run, "a.obj", "_load");
    assert_eq!(
        (&load["status"], &load["address"]),
        (&"found".into(), &4.into())
    );
}

/// LOCATE-2: a member is linked only when every function it defines is found.
#[test]
fn locate_counts_member_linked_only_when_all_functions_are_found() {
    let run = locate(&["--all"]);
    assert_eq!(function(&run, "a.obj", "_two")["address"], 10);
    assert_eq!(function(&run, "b.obj", "_one")["status"], "absent");
    assert_eq!(
        (linked(&run, "a.obj"), linked(&run, "b.obj")),
        (true, false)
    );
    assert_eq!(run.json["linked"], 1);
}

/// LOCATE-3: a function at several places is ambiguous, and its member is not linked.
#[test]
fn locate_reports_function_at_several_places_as_ambiguous() {
    let run = locate(&[]);
    let zero = function(&run, "c.obj", "_zero");
    assert_eq!(
        (&zero["status"], &zero["places"]),
        (&"ambiguous".into(), &2.into())
    );
    assert!(!linked(&run, "c.obj"));
}

/// LOCATE-4: a shared place goes to the one claimant whose member is otherwise found.
#[test]
fn locate_gives_shared_place_only_to_member_found_in_full() {
    let code = [&[0xcc][..], TWO, ONE, &[0xcc]].concat();
    let run = locate_in(
        &code,
        &[
            ("p.obj", &[("_p", TWO, None), ("_s", ONE, None)]),
            ("q.obj", &[("_q", ONE, None), ("_z", ZERO, None)]),
        ],
    );
    assert_eq!(function(&run, "p.obj", "_s")["status"], "found");
    let q = function(&run, "q.obj", "_q");
    assert_eq!(q["status"], "ambiguous");
    assert!(
        q["shared"]
            .as_array()
            .is_some_and(|shared| shared.iter().any(|item| item == "p.obj:_s")),
        "{q}"
    );
    assert_eq!(
        (linked(&run, "p.obj"), linked(&run, "q.obj")),
        (true, false)
    );

    let twins = locate_in(
        &code,
        &[
            ("x.obj", &[("_x", ONE, None)]),
            ("y.obj", &[("_y", ONE, None)]),
        ],
    );
    assert_eq!(
        (
            &function(&twins, "x.obj", "_x")["status"],
            &function(&twins, "y.obj", "_y")["status"]
        ),
        (&"ambiguous".into(), &"ambiguous".into())
    );
    assert_eq!(twins.json["linked"], 0);
}

/// LOCATE-5: without `--all`, a member with nothing placed is counted, not listed.
#[test]
fn locate_counts_members_with_nothing_placed_instead_of_listing_them() {
    let run = locate(&[]);
    let listed: Vec<&str> = succeeds(&run)["members"]
        .as_array()
        .expect("members")
        .iter()
        .filter_map(|item| item["member"].as_str())
        .collect();
    assert_eq!(listed, ["a.obj", "c.obj"]);
    assert_eq!(run.json["unplaced"], 1);
}

/// LOCATE-5: without `--all`, a listed member counts its absent functions.
#[test]
fn locate_counts_listed_members_absent_functions() {
    let code = [&[0xcc][..], ONE, &[0xcc]].concat();
    let run = locate_in(
        &code,
        &[("q.obj", &[("_q", ONE, None), ("_z", ZERO, None)])],
    );
    let member = &succeeds(&run)["members"][0];
    let names: Vec<&str> = member["functions"]
        .as_array()
        .expect("functions")
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert_eq!((names, &member["absent"]), (vec!["_q"], &1.into()));
}

/// LOCATE-6: a Microsoft `.lib` member keeps the full name its NUL-ended `//` entry gives.
#[test]
fn locate_reads_microsoft_long_member_names() {
    let world = World::new();
    fs::write(
        world.project().join("image.obj"),
        object(&[("_image", &[0xcc], None)]),
    )
    .expect("image");
    let library = lib(&[
        ("first_long_member.obj", object(&[("_one", ONE, None)])),
        ("second_long_member.obj", object(&[("_two", TWO, None)])),
    ]);
    fs::write(world.project().join("sdk.lib"), library).expect("library");
    let run = world.rbit(&["locate", "image.obj", "sdk.lib", "--all"]);
    let listed: Vec<&str> = succeeds(&run)["members"]
        .as_array()
        .expect("members")
        .iter()
        .filter_map(|item| item["member"].as_str())
        .collect();
    assert_eq!(listed, ["first_long_member.obj", "second_long_member.obj"]);
}

/// `(status, address, linked)` of the first function of each member a run lists.
fn entries(run: &Run) -> Vec<(String, Option<u64>, bool)> {
    succeeds(run)["members"]
        .as_array()
        .expect("members")
        .iter()
        .map(|item| {
            let first = &item["functions"][0];
            (
                first["status"].as_str().expect("status").to_owned(),
                first["address"].as_u64(),
                item["linked"] == true,
            )
        })
        .collect()
}

/// LOCATE-7: the copy of a member from the earliest archive is found, later copies are not.
#[test]
fn locate_counts_copies_of_one_member_in_several_archives_once() {
    let code = [&[0xcc][..], ONE, &[0xcc]].concat();
    let copy: &Members<'_> = &[("a.obj", &[("_one", ONE, None)])];
    let run = locate_named(&[("_image", &code, None)], &[copy, copy]);
    assert_eq!(
        entries(&run),
        [
            ("found".to_owned(), Some(1), true),
            ("ambiguous".to_owned(), None, false)
        ]
    );
    assert_eq!(run.json["linked"], 1);
    assert_eq!(
        run.json["members"][1]["functions"][0]["shared"][0],
        "a.obj:_one"
    );
}

/// LOCATE-13: a member with some functions found and the rest absent is stripped, not linked.
#[test]
fn locate_counts_stripped_members_beside_linked() {
    let code = [&[0xcc][..], ONE, &[0xcc], ONE, &[0xcc], TWO, &[0xcc]].concat();
    let run = locate_in(
        &code,
        &[
            ("q.obj", &[("_q", TWO, None), ("_z", ZERO, None)]),
            ("d.obj", &[("_d", ONE, None)]),
        ],
    );
    let json = succeeds(&run);
    assert_eq!(json["members"][0]["stripped"], true);
    assert_eq!(json["members"][0]["linked"], false);
    assert_eq!(json["members"][1].get("stripped"), None);
    assert_eq!((&json["linked"], &json["stripped"]), (&0.into(), &1.into()));
}

/// LOCATE-12: a function copied into versions of a member that differ elsewhere is claimed once.
#[test]
fn locate_counts_copies_of_one_function_in_differing_members_once() {
    let code = [&[0xcc][..], ONE, &[0xcc]].concat();
    let first: &Members<'_> = &[("a.obj", &[("_one", ONE, None), ("_two", TWO, None)])];
    let second: &Members<'_> = &[("a.obj", &[("_one", ONE, None), ("_zero", ZERO, None)])];
    let run = locate_named(&[("_image", &code, None)], &[first, second]);
    assert_eq!(
        entries(&run),
        [
            ("found".to_owned(), Some(1), false),
            ("ambiguous".to_owned(), None, false)
        ]
    );
    assert_eq!(
        run.json["members"][1]["functions"][0]["shared"][0],
        "a.obj:_one"
    );
}

/// LOCATE-8: a function at several places is found where its member's other function puts it.
#[test]
fn locate_places_short_function_beside_members_other_function() {
    let member: &Members<'_> = &[("m.obj", &[("_one", ONE, None), ("_zero", ZERO, None)])];
    let beside = [ZERO, &[0xcc], ONE, ZERO, &[0xcc]].concat();
    let run = locate_named(&[("_image", &beside, None)], &[member]);
    let zero = &succeeds(&run)["members"][0]["functions"][1];
    assert_eq!(
        (&zero["status"], &zero["address"]),
        (&"found".into(), &10.into())
    );
    assert!(linked(&run, "m.obj"));

    let apart = [ZERO, &[0xcc], ONE, &[0xcc], ZERO].concat();
    let run = locate_named(&[("_image", &apart, None)], &[member]);
    let zero = &succeeds(&run)["members"][0]["functions"][1];
    assert_eq!(
        (&zero["status"], &zero["places"]),
        (&"ambiguous".into(), &2.into())
    );
}

/// A COFF i386 object that holds each `(name, code)` function in a `.text` section of its
/// own, aligned to 4 bytes, as an object compiled with a section per function does.
fn sectioned_object(functions: &[(&str, &[u8])]) -> Vec<u8> {
    let mut object = write::Object::new(BinaryFormat::Coff, Architecture::I386, Endianness::Little);
    object.set_mangling(write::Mangling::None);
    for (name, code) in functions {
        let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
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
    }
    object.write().expect("object")
}

/// Runs `rbit locate` on an image `code` and a member with `_one` and `_zero` in two sections.
fn locate_sectioned(code: &[u8]) -> Run {
    let world = World::new();
    fs::write(
        world.project().join("image.obj"),
        object(&[("_image", code, None)]),
    )
    .expect("image");
    let member = sectioned_object(&[("_one", ONE), ("_zero", ZERO)]);
    fs::write(world.project().join("sdk.a"), archive(&[("m.obj", member)])).expect("library");
    world.rbit(&["locate", "image.obj", "sdk.a"])
}

/// LOCATE-11: a function in a later same-named section is found where the aligned layout puts it.
#[test]
fn locate_places_short_function_in_members_next_section() {
    // `_one` at 4..10, padding to 12, where the second section starts.
    let aligned = [ZERO, &[0xcc], ONE, &[0xcc; 2], ZERO].concat();
    let run = locate_sectioned(&aligned);
    let zero = &succeeds(&run)["members"][0]["functions"][1];
    assert_eq!(
        (&zero["status"], &zero["address"]),
        (&"found".into(), &12.into())
    );
    assert!(linked(&run, "m.obj"));
}

/// LOCATE-11: with no copy at the aligned place the function stays ambiguous.
#[test]
fn locate_leaves_short_function_ambiguous_off_aligned_place() {
    let unaligned = [ZERO, &[0xcc], ONE, &[0xcc], ZERO].concat();
    let run = locate_sectioned(&unaligned);
    let zero = &succeeds(&run)["members"][0]["functions"][1];
    assert_eq!(
        (&zero["status"], &zero["places"]),
        (&"ambiguous".into(), &2.into())
    );
    assert!(!linked(&run, "m.obj"));
}

/// LOCATE-9: the binary's symbol of the same name settles which place is the function's.
#[test]
fn locate_settles_places_by_binarys_symbol_names() {
    let member: &Members<'_> = &[("t.obj", &[("_zero", ZERO, None)])];
    let run = locate_named(&[("_pad", ZERO, None), ("_zero", ZERO, None)], &[member]);
    assert_eq!(entries(&run), [("found".to_owned(), Some(3), true)]);

    let twins: &Members<'_> = &[
        ("x.obj", &[("_x", ONE, None)]),
        ("y.obj", &[("_y", ONE, None)]),
    ];
    let run = locate_named(&[("_pad", &[0xcc], None), ("_y", ONE, None)], &[twins]);
    assert_eq!(
        entries(&run),
        [
            ("ambiguous".to_owned(), None, false),
            ("found".to_owned(), Some(1), true)
        ]
    );
    assert_eq!(
        run.json["members"][0]["functions"][0]["shared"][0],
        "y.obj:_y"
    );
}

/// LOCATE-10: a relocated MIPS `lw` is masked only in its immediate, so `sw` is not a place.
#[test]
fn locate_10_mips_opcode_difference_is_not_place() {
    let reloc = Some(("_data", object::elf::R_MIPS_LO16));
    let place = |code: &'static [u8]| {
        let world = World::new();
        fs::write(
            world.project().join("image.o"),
            mips_object_with(&[("_image", code, None)]),
        )
        .expect("image");
        let member = mips_object_with(&[("_load", LOAD_WORD, reloc)]);
        fs::write(world.project().join("sdk.a"), archive(&[("a.o", member)])).expect("library");
        world.rbit(&["locate", "image.o", "sdk.a", "--all"])
    };

    let patched = place(LOAD_WORD_LINKED);
    let load = function(&patched, "a.o", "_load");
    assert_eq!(load["status"], "found", "{}", patched.json);

    let stored = place(STORE_WORD);
    let store = function(&stored, "a.o", "_load");
    assert_eq!(store["status"], "absent", "{}", stored.json);
}
