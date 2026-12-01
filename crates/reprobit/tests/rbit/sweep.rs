//! The sweep that ends each writing command: idle leftovers go, needed and recent items stay.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::{World, succeeds};

const OFF: (&str, &str) = ("REPROBIT_AUTO_GC", "off");

/// A world whose catalog also lists `spare`, a copy of `fake-cc` the project doesn't name. `spare`
/// is installed and the project is set up and built once, all with the sweep off.
fn arranged() -> World {
    let world = World::new();
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog");
    fs::write(
        &catalog,
        format!("{text}\n{}", text.replace("fake-cc", "spare")),
    )
    .expect("catalog");
    succeeds(&world.rbit_env(&[OFF], &["tool", "install", "spare"]));
    succeeds(&world.rbit_env(&[OFF], &["setup"]));
    succeeds(&world.rbit_env(&[OFF], &["build"]));
    world
}

fn install(world: &World, id: &str) -> PathBuf {
    world.home().join("tools").join(id).join("1")
}

/// Makes `id`'s install look unused for 30 days.
fn age(world: &World, id: &str) {
    let receipt = install(world, id).join(".reprobit-tool.toml");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&receipt)
        .expect("receipt");
    file.set_modified(SystemTime::now() - Duration::from_hours(30 * 24))
        .expect("age");
}

/// SWEEP-1: an idle tool the project doesn't name goes; the project's tool and cache stay.
#[test]
fn sweep_1_an_idle_tool_the_project_does_not_name_goes() {
    let world = arranged();
    age(&world, "spare");
    age(&world, "fake-cc");

    succeeds(&world.rbit(&["setup"]));

    assert!(!install(&world, "spare").exists(), "spare stayed");
    assert!(install(&world, "fake-cc").exists(), "fake-cc went");
    assert_eq!(
        succeeds(&world.rbit_env(&[OFF], &["build"]))["steps"][0]["cached"],
        true
    );
}

/// SWEEP-2: resolving a tool's command counts as a use.
#[test]
fn sweep_2_a_use_keeps_a_tool() {
    let world = arranged();
    age(&world, "spare");

    succeeds(&world.rbit(&["tool", "which", "spare", "cc"]));
    succeeds(&world.rbit(&["setup"]));

    assert!(install(&world, "spare").exists(), "spare went");
}

/// SWEEP-3: a second writing command within 24 hours doesn't sweep.
#[test]
fn sweep_3_one_sweep_a_day() {
    let world = arranged();
    succeeds(&world.rbit(&["setup"]));
    age(&world, "spare");

    succeeds(&world.rbit(&["setup"]));

    assert!(install(&world, "spare").exists(), "spare went");
}

/// SWEEP-4: `REPROBIT_AUTO_GC=off` turns the sweep off.
#[test]
fn sweep_4_the_sweep_turns_off() {
    let world = arranged();
    age(&world, "spare");
    // No sweep ran today, whatever the arranging commands did, so only the switch keeps `spare`.
    let stamp = world.home().join(".swept");
    if stamp.exists() {
        fs::remove_file(&stamp).expect("stamp");
    }

    succeeds(&world.rbit_env(&[OFF], &["setup"]));

    assert!(install(&world, "spare").exists(), "spare went");
}
