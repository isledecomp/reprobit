use super::read_script;
use crate::catalog::Tool;
use crate::digest;

const SCRIPT: &[u8] = b"function propose() return {} end";

fn addon(entry: Option<&str>, pin: Option<&str>) -> Tool {
    Tool {
        kind: "addon".into(),
        entry: entry.map(str::to_owned),
        verify: pin
            .map(|pin| ("init.lua".to_owned(), pin.to_owned()))
            .into_iter()
            .collect(),
        ..Tool::default()
    }
}

fn installed(script: &[u8]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("init.lua"), script).expect("writes the script");
    dir
}

#[test]
fn addon_1_a_script_that_matches_its_pin_is_read() {
    let dir = installed(SCRIPT);
    let tool = addon(Some("init.lua"), Some(&digest::bytes(SCRIPT)));

    let source = read_script(&tool, dir.path()).expect("the pinned script reads");

    assert_eq!(source, SCRIPT);
}

#[test]
fn addon_1_a_script_whose_hash_differs_is_refused_with_both_digests() {
    let dir = installed(b"function propose() return { { 'schedule' } } end");
    let pin = digest::bytes(SCRIPT);
    let tool = addon(Some("init.lua"), Some(&pin));

    let error = read_script(&tool, dir.path()).expect_err("a changed script is refused");

    let message = format!("{error:#}");
    assert!(message.contains(&pin), "{message}");
    assert!(
        message.contains(&digest::bytes(
            b"function propose() return { { 'schedule' } } end"
        )),
        "{message}"
    );
}

#[test]
fn addon_1_an_add_on_without_an_entry_or_a_pin_is_refused() {
    let dir = installed(SCRIPT);

    let unnamed = read_script(&addon(None, Some(&digest::bytes(SCRIPT))), dir.path());
    let unpinned = read_script(&addon(Some("init.lua"), None), dir.path());

    assert!(format!("{:#}", unnamed.unwrap_err()).contains("entry"));
    assert!(format!("{:#}", unpinned.unwrap_err()).contains("pin"));
}
