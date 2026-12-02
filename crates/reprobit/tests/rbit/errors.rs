//! The typed failure every `--json` error and MCP error carries.

use std::fs;

use serde_json::{Value, json};

use super::{Run, World};

fn failed(run: &Run) -> (&Value, &Value) {
    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    (&run.json["kind"], &run.json["retryable"])
}

/// ERROR-1: a missing object fails with `kind` `io` and `retryable` false.
#[test]
fn error_1_a_missing_object_is_an_io_error_not_worth_retrying() {
    let world = World::new();
    let run = world.rbit(&["score", "absent.obj", "other.obj"]);
    assert_eq!(failed(&run), (&json!("io"), &json!(false)));
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("absent.obj")),
        "{}",
        run.json
    );
}

/// ERROR-3: an unknown command or flag is a typed usage error under `--json`.
#[test]
fn error_3_a_command_line_that_does_not_parse_is_a_usage_error() {
    let world = World::new();
    for (args, rejected) in [
        (&["nosuch"][..], "nosuch"),
        (&["score", "--nosuch"][..], "--nosuch"),
    ] {
        let run = world.rbit(args);
        assert_eq!(failed(&run), (&json!("usage"), &json!(false)), "{args:?}");
        assert!(
            run.json["error"]
                .as_str()
                .is_some_and(|error| error.contains(rejected)),
            "{}",
            run.json
        );
    }
}

/// ERROR-4: verify on a project with no target fails instead of passing.
#[test]
fn error_4_verify_without_a_target_is_a_usage_error() {
    let run = World::without_targets().rbit(&["verify"]);
    assert_eq!(failed(&run), (&json!("usage"), &json!(false)));
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("[[target]]")),
        "{}",
        run.json
    );
}

/// ERROR-4: status asks for a target instead of suggesting verify.
#[test]
fn error_4_status_without_a_target_says_what_to_add() {
    let world = World::without_targets();
    assert_eq!(world.rbit(&["setup"]).code, 0);
    let run = world.rbit(&["status"]);
    let next = run.json["next"].as_str().expect("next");
    assert!(
        next.contains("[[target]]") && !next.contains("rbit verify"),
        "{}",
        run.json
    );
}

/// ERROR-3: help is not an error, under `--json` too.
#[test]
fn error_3_help_is_not_an_error() {
    let run = World::new().rbit(&["--help"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
}

/// ERROR-1: a directory with no project is an io error that names the directory.
#[test]
fn error_1_a_missing_project_is_an_io_error_not_worth_retrying() {
    let world = World::new();
    let run = world.rbit(&["verify", "absent-project"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert_eq!(failed(&run), (&json!("io"), &json!(false)));
    assert!(
        run.json["error"]
            .as_str()
            .is_some_and(|error| error.contains("absent-project")),
        "{}",
        run.json
    );
}

/// ERROR-1: the MCP error for the same call carries the same `kind` and `retryable`.
#[test]
fn error_1_an_mcp_error_carries_the_same_kind() {
    let world = World::new();
    let dir = world.project().to_string_lossy().into_owned();
    let replies = super::mcp::session(
        &world,
        &[(
            "tools/call",
            json!({ "name": "score", "arguments": { "dir": dir, "reference": "absent.obj", "built": "other.obj" } }),
        )],
    );
    let reply = &replies[0];
    assert_eq!(reply["isError"], json!(true), "{reply}");
    let text = reply["content"][0]["text"].as_str().expect("text");
    let error: Value = serde_json::from_str(text).expect("JSON error");
    assert_eq!(
        (&error["kind"], &error["retryable"]),
        (&json!("io"), &json!(false)),
        "{error}"
    );
}

/// ERROR-2: a download from a host that does not answer fails as a retryable network error.
#[test]
fn error_2_an_unreachable_host_is_a_retryable_network_error() {
    let world = World::new();
    let catalog = world.temp.path().join("catalog.toml");
    let text = fs::read_to_string(&catalog).expect("catalog");
    let start = text.find("url = ").expect("url line");
    let end = start + text[start..].find('\n').expect("line end");
    let unreachable = format!(
        "{}url = \"http://127.0.0.1:9/cc\"{}",
        &text[..start],
        &text[end..]
    );
    fs::write(&catalog, unreachable).expect("catalog");
    let run = world.rbit(&["tool", "install", "fake-cc"]);
    assert_eq!(failed(&run), (&json!("network"), &json!(true)));
}
