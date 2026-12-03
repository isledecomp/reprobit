use std::time::Duration;

use serde_json::json;

use super::{Halt, Limits, Script};
use crate::limits::Stop;

fn load(source: &str) -> Script {
    Script::load(source.as_bytes(), "test.lua", Limits::default()).expect("the script loads")
}

#[test]
fn addon_1_a_script_returns_its_proposals_as_json() {
    let script = load("function propose(symbol) return { { 'schedule', symbol } } end");

    let value = script.call("propose", "_f").expect("propose runs");

    assert_eq!(value, json!([["schedule", "_f"]]));
}

#[test]
fn addon_2_the_sandbox_has_no_way_out() {
    let script = load(
        "function probe()
           return { io = io == nil, os = os == nil, debug = debug == nil,
                    package = package == nil, require = require == nil,
                    load = load == nil, loadstring = loadstring == nil,
                    loadfile = loadfile == nil, dofile = dofile == nil,
                    dump = string.dump == nil, coroutine = coroutine == nil }
         end",
    );

    let value = script.call("probe", ()).expect("probe runs");

    let absent = value.as_object().expect("a table");
    assert_eq!(absent.len(), 11);
    for (name, gone) in absent {
        assert_eq!(gone, &json!(true), "{name} is reachable");
    }
}

#[cfg(not(feature = "luau"))]
fn bytecode() -> Vec<u8> {
    mlua::Lua::new()
        .load("x = 1")
        .into_function()
        .expect("compiles")
        .dump(false)
}

#[cfg(feature = "luau")]
fn bytecode() -> Vec<u8> {
    mlua::chunk::Compiler::new()
        .compile("x = 1")
        .expect("compiles")
}

#[test]
fn addon_2_a_precompiled_chunk_is_refused() {
    let chunk = bytecode();

    let loaded = Script::load(&chunk, "bytecode.lua", Limits::default());

    assert!(matches!(loaded, Err(Halt::Failed(_))), "{loaded:?}");
}

#[test]
fn addon_3_an_endless_loop_stops_on_its_budget() {
    let script = load("function spin() while true do end end");
    script.set_limits(Limits {
        instructions: 10_000,
        ..Limits::default()
    });

    assert_eq!(script.call("spin", ()), Err(Halt::Stopped(Stop::Budget)));
}

#[test]
fn addon_3_a_raised_budget_still_stops_on_the_timeout() {
    let script = load("function spin() while true do end end");
    script.set_limits(Limits {
        instructions: u64::MAX,
        timeout: Duration::from_millis(50),
        ..Limits::default()
    });

    assert_eq!(script.call("spin", ()), Err(Halt::Stopped(Stop::Timeout)));
}

#[test]
fn addon_3_pcall_cannot_swallow_a_stop() {
    let script =
        load("function spin() while true do pcall(function() while true do end end) end end");
    script.set_limits(Limits {
        instructions: 10_000,
        ..Limits::default()
    });

    assert_eq!(script.call("spin", ()), Err(Halt::Stopped(Stop::Budget)));
}

#[test]
fn addon_3_a_large_allocation_stops_on_the_memory_limit() {
    let script = load("function grow() return string.rep('x', 64 * 1024 * 1024) end");
    script.set_limits(Limits {
        memory: 4 << 20,
        ..Limits::default()
    });

    assert_eq!(script.call("grow", ()), Err(Halt::Stopped(Stop::Memory)));
}

#[test]
fn addon_3_a_script_error_is_a_failure_not_a_stop() {
    let script = load("function fail() error('no') end");

    let halt = script.call("fail", ()).expect_err("fails");

    assert!(
        matches!(&halt, Halt::Failed(message) if message.contains("no")),
        "{halt:?}"
    );
}
