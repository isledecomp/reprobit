//! `sdk` catalog entries: library archives that install without commands.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::Digest as _;

use super::{World, archives, succeeds};

/// Adds the catalog entry `[tools.<id>]` with `lines`, fetching the archive `file`.
fn add_archive(world: &World, id: &str, lines: &str, file: &Path) {
    let pin = hex::encode(sha2::Sha256::digest(fs::read(file).expect("archive")));
    let catalog = world.temp.path().join("catalog.toml");
    let entry = format!(
        "[tools.{id}]\nversion = \"1\"\n{lines}\n[[tools.{id}.get]]\nurl = {url:?}\nsha256 = \"{pin}\"\n",
        url = file.display().to_string(),
    );
    fs::write(
        &catalog,
        fs::read_to_string(&catalog).expect("catalog") + &entry,
    )
    .expect("catalog");
}

fn mirror(world: &World, name: &str) -> PathBuf {
    world.temp.path().join("mirror").join(name)
}

const SDK_FILES: [(&str, &[u8]); 2] = [
    ("lib/libc.a", b"archive bytes"),
    ("include/stdio.h", b"header bytes"),
];

/// The paths a `tool install` row lists under `key`.
fn listed(row: &serde_json::Value, key: &str) -> Vec<String> {
    row[key]
        .as_array()
        .unwrap_or_else(|| panic!("no {key} in {row}"))
        .iter()
        .map(|path| path.as_str().expect("path").to_owned())
        .collect()
}

/// TOOLS-7: installing an `sdk` reports its root and the lib and include directories it lists.
#[test]
fn tools_7_an_sdk_install_reports_its_lib_and_include_directories() {
    let world = World::new();
    let archive = mirror(&world, "sdk.zip");
    archives::zip(&archive, &SDK_FILES);
    add_archive(
        &world,
        "fake-lib",
        "kind = \"sdk\"\nlib = [\"lib\"]\ninclude = [\"include\"]\n",
        &archive,
    );

    let json = succeeds(&world.rbit(&["tool", "install", "fake-lib"])).clone();

    let row = &json[0];
    let root = Path::new(row["path"].as_str().expect("root"));
    assert_eq!(listed(row, "lib"), [root.join("lib").display().to_string()]);
    assert_eq!(
        listed(row, "include"),
        [root.join("include").display().to_string()]
    );
    assert!(root.join("lib/libc.a").is_file());
}

/// TOOLS-7: a listed directory the archive lacks fails the install and installs nothing.
#[test]
fn tools_7_a_missing_include_directory_fails_the_install() {
    let world = World::new();
    let archive = mirror(&world, "sdk.zip");
    archives::zip(&archive, &SDK_FILES);
    add_archive(
        &world,
        "fake-lib",
        "kind = \"sdk\"\ninclude = [\"missing\"]\n",
        &archive,
    );

    let run = world.rbit(&["tool", "install", "fake-lib"]);

    assert_eq!(run.code, 2, "{}", run.json);
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("missing")),
        "{}",
        run.json
    );
    let listing = succeeds(&world.rbit(&["tool", "list", "fake-lib", "--installed"])).clone();
    assert_eq!(listing.as_array().map(Vec::len), Some(0), "{listing}");
}

/// TOOLS-8: `which` and `run` refuse an `sdk`, and nothing runs.
#[cfg(unix)]
#[test]
fn tools_8_an_sdk_is_never_run() {
    let world = World::new();
    let archive = mirror(&world, "sdk.zip");
    archives::zip(&archive, &[("bin/tool", b"#!/bin/sh\ntouch ran\n")]);
    add_archive(&world, "fake-lib", "kind = \"sdk\"\n", &archive);
    succeeds(&world.rbit(&["tool", "install", "fake-lib"]));

    for args in [
        &["tool", "which", "fake-lib", "tool"][..],
        &["tool", "run", "fake-lib:tool"][..],
    ] {
        let run = world.rbit(args);

        assert_eq!(run.code, 2, "{args:?}: {}", run.json);
        assert!(
            run.json["error"]
                .as_str()
                .is_some_and(|error| error.contains("sdk")),
            "{args:?}: {}",
            run.json
        );
    }
    assert!(!world.project().join("ran").exists());
}

/// TOOLS-8: an `sdk` entry with a `bin` map does not install.
#[test]
fn tools_8_an_sdk_with_a_bin_map_fails_to_install() {
    let world = World::new();
    let archive = mirror(&world, "sdk.zip");
    archives::zip(&archive, &[("bin/tool", b"x")]);
    add_archive(
        &world,
        "fake-lib",
        "kind = \"sdk\"\nbin = { tool = \"bin/tool\" }\n",
        &archive,
    );

    let run = world.rbit(&["tool", "install", "fake-lib"]);

    assert_eq!(run.code, 2, "{}", run.json);
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("sdk")),
        "{}",
        run.json
    );
}

/// TOOLS-9: a 7z and a RAR archive unpack with the archive's bytes.
#[test]
fn tools_9_a_rar_or_7z_archive_unpacks() {
    let world = World::new();
    let files: [(&str, &[u8]); 2] = [("lib/a.lib", b"library"), ("include/a.h", b"header")];
    let sevenz = mirror(&world, "sdk.7z");
    archives::sevenz(&sevenz, &files);
    let rar = mirror(&world, "sdk.rar");
    archives::rar(&rar, &files);
    add_archive(&world, "lib-7z", "kind = \"sdk\"\n", &sevenz);
    add_archive(&world, "lib-rar", "kind = \"sdk\"\n", &rar);

    for id in ["lib-7z", "lib-rar"] {
        let json = succeeds(&world.rbit(&["tool", "install", id])).clone();

        let root = Path::new(json[0]["path"].as_str().expect("root"));
        for (name, bytes) in files {
            assert_eq!(fs::read(root.join(name)).expect(name), bytes, "{id} {name}");
        }
    }
}

/// TOOLS-9: a 7z entry that climbs out with `..` stays inside the install.
#[test]
fn tools_9_a_climbing_7z_entry_stays_inside_the_install() {
    let world = World::new();
    let sevenz = mirror(&world, "sdk.7z");
    archives::sevenz(&sevenz, &[("../escape.txt", b"x"), ("ok.txt", b"y")]);
    add_archive(&world, "lib-7z", "kind = \"sdk\"\n", &sevenz);

    let json = succeeds(&world.rbit(&["tool", "install", "lib-7z"])).clone();

    let root = Path::new(json[0]["path"].as_str().expect("root"));
    assert!(root.join("escape.txt").is_file());
    assert!(!root.parent().expect("parent").join("escape.txt").exists());
}

/// TOOLS-11: a tar hard link becomes a second name for its file inside the install.
#[test]
fn tools_11_a_tar_hard_link_names_a_file_in_the_install() {
    let world = World::new();
    let tar = mirror(&world, "sdk.tar");
    archives::tar(
        &tar,
        &[("bin/flex++", b"scanner")],
        &[("bin/flex", "bin/flex++")],
    );
    add_archive(&world, "lib-tar", "kind = \"sdk\"\n", &tar);

    let json = succeeds(&world.rbit(&["tool", "install", "lib-tar"])).clone();

    let root = Path::new(json[0]["path"].as_str().expect("root"));
    assert_eq!(
        fs::read(root.join("bin/flex++")).expect("flex++"),
        b"scanner"
    );
    assert_eq!(fs::read(root.join("bin/flex")).expect("flex"), b"scanner");
}

/// TOOLS-11: a tar hard link to a file the install does not hold fails the install.
#[test]
fn tools_11_a_hard_link_to_a_missing_file_fails_the_install() {
    let world = World::new();
    let tar = mirror(&world, "sdk.tar");
    archives::tar(&tar, &[("ok.txt", b"y")], &[("bin/bad", "missing.txt")]);
    add_archive(&world, "lib-tar", "kind = \"sdk\"\n", &tar);

    let run = world.rbit(&["tool", "install", "lib-tar"]);

    assert_ne!(run.code, 0, "{}", run.json);
    assert!(run.stderr.contains("bin/bad"), "{}", run.stderr);
}
