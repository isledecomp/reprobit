#![cfg(test)]
//! What the shipped catalog covers, as floors a release must not fall below, and the rule that
//! it never names a tool that costs money: every entry downloads from a public source.

use std::fs;
use std::path::Path;

use toml::Table;

fn catalog() -> Table {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/tools.toml");
    fs::read_to_string(path)
        .expect("catalog/tools.toml")
        .parse()
        .expect("catalog parses")
}

fn tools(catalog: &Table) -> &Table {
    catalog["tools"].as_table().expect("[tools]")
}

fn tagged(catalog: &Table, tag: &str) -> usize {
    tools(catalog)
        .values()
        .filter(|tool| {
            tool.get("tags")
                .and_then(|tags| tags.as_array())
                .is_some_and(|tags| tags.iter().any(|found| found.as_str() == Some(tag)))
        })
        .count()
}

#[test]
fn catalog_covers_architectures_and_roles_decompilation_needs() {
    let catalog = catalog();
    for (tag, floor) in [("x86", 8), ("mips", 12), ("ppc", 6), ("arm", 4)] {
        let found = tagged(&catalog, tag);
        assert!(found >= floor, "{tag}: {found} tools, want {floor}");
    }
    for tag in [
        "decompile",
        "disasm",
        "diff",
        "split",
        "match",
        "proof",
        "mcp",
        "ghidra",
    ] {
        assert!(tagged(&catalog, tag) >= 1, "no tool tagged {tag}");
    }
    let kinds: Vec<&str> = tools(&catalog)
        .values()
        .filter_map(|tool| tool.get("kind").and_then(|kind| kind.as_str()))
        .collect();
    for kind in ["compiler", "tool", "runtime", "addon", "sdk"] {
        assert!(kinds.contains(&kind), "no {kind}");
    }
    assert!(
        tools(&catalog).len() >= 37,
        "{} tools",
        tools(&catalog).len()
    );
}

#[test]
fn decomp_me_collection_serves_every_platform_it_names() {
    let catalog = catalog();
    let platforms = catalog["collections"]["decompme"]["platforms"]
        .as_table()
        .expect("platforms");
    assert!(platforms.len() >= 17, "{} platforms", platforms.len());
    let mut compilers = 0;
    for (platform, list) in platforms {
        let count = list.as_array().expect("compiler list").len();
        assert!(count >= 1, "{platform} lists no compiler");
        compilers += count;
    }
    assert!(compilers >= 230, "{compilers} compilers");
}

#[test]
fn no_catalog_entry_needs_purchase_or_account() {
    let catalog = catalog();
    for (id, tool) in tools(&catalog) {
        let licence = tool["license"].as_str().unwrap_or_default().to_lowercase();
        assert!(
            !["commercial", "paid", "trial", "subscription"]
                .iter()
                .any(|word| licence.contains(word)),
            "{id}: licence {licence:?}"
        );
        let gets = tool.get("get").and_then(|get| get.as_array());
        for get in gets.into_iter().flatten() {
            let source = ["url", "git", "oci", "pypi", "npm"]
                .iter()
                .find_map(|key| get.get(key).and_then(|value| value.as_str()));
            let source = source.unwrap_or_else(|| panic!("{id}: a get names no source"));
            let authority = source.split("://").nth(1).unwrap_or("").split('/').next();
            assert!(
                !authority.unwrap_or("").contains('@'),
                "{id}: {source} embeds credentials"
            );
        }
    }
}

#[test]
fn proof_1_catalog_lean_is_release_lean_toolchain_pins() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pin = fs::read_to_string(root.join("lean-toolchain")).expect("lean-toolchain");
    let release = pin
        .trim()
        .strip_prefix("leanprover/lean4:v")
        .expect("lean-toolchain names a leanprover/lean4 release");
    let catalog = catalog();
    let lean = tools(&catalog)["lean"].as_table().expect("[tools.lean]");
    assert_eq!(lean["version"].as_str(), Some(release));
    for get in lean["get"].as_array().expect("lean downloads") {
        let url = get["url"].as_str().expect("url");
        assert!(
            url.contains(&format!("/v{release}/")),
            "{url} is not v{release}"
        );
    }
    assert!(!root.join("proofs/lean-toolchain").exists());
}

/// ADDON-1: an add-on is a script, `init.lua`, pinned by SHA-256, and the pinned script is
/// the one the repository ships at `catalog/addons/<id>/init.lua`.
#[test]
fn addon_1_every_add_on_is_init_lua_pinned_by_sha_256() {
    use sha2::{Digest, Sha256};

    let catalog = catalog();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/addons");
    let mut found = 0;
    for (id, tool) in tools(&catalog) {
        if tool.get("kind").and_then(|kind| kind.as_str()) != Some("addon") {
            continue;
        }
        found += 1;
        assert_eq!(
            tool.get("entry").and_then(|entry| entry.as_str()),
            Some("init.lua"),
            "{id}: entry"
        );
        let pin = tool
            .get("verify")
            .and_then(|verify| verify.get("init.lua"))
            .and_then(|pin| pin.as_str())
            .unwrap_or_else(|| panic!("{id}: no SHA-256 pin for init.lua"));
        let script = fs::read(root.join(id).join("init.lua"))
            .unwrap_or_else(|error| panic!("{id}: catalog/addons/{id}/init.lua: {error}"));
        let digest = hex::encode(Sha256::digest(script));
        assert_eq!(
            pin, digest,
            "{id}: the pin is not the shipped script's hash"
        );
        for fetch in tool
            .get("get")
            .and_then(|get| get.as_array())
            .into_iter()
            .flatten()
        {
            assert_eq!(
                fetch.get("sha256").and_then(|sha| sha.as_str()),
                Some(digest.as_str()),
                "{id}: a download's sha256 is not the shipped script's hash"
            );
        }
        assert!(
            tool.get("bin").is_none(),
            "{id}: an add-on has no executable"
        );
    }
    assert!(found >= 1, "no add-on in the catalog");
}

/// TOOLS-10: every `sdk` entry is a pinned, proprietary archive from the archive.org item
/// `ps2_sdks`, and there are 41 of them.
#[test]
fn tools_10_sdk_entries_are_pinned_archive_org_downloads() {
    let catalog = catalog();
    let mut found = 0;
    for (id, tool) in tools(&catalog) {
        if tool.get("kind").and_then(|kind| kind.as_str()) != Some("sdk") {
            continue;
        }
        found += 1;
        assert!(id.starts_with("ps2-sdk/"), "{id}: id");
        for field in ["homepage", "version", "summary"] {
            assert!(
                tool.get(field)
                    .and_then(|value| value.as_str())
                    .is_some_and(|value| !value.is_empty()),
                "{id}: {field}"
            );
        }
        assert_eq!(
            tool["license"].as_str(),
            Some("proprietary"),
            "{id}: license"
        );
        assert!(tool.get("bin").is_none(), "{id}: an sdk has no commands");
        let gets = tool["get"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: no get"));
        assert!(!gets.is_empty(), "{id}: no get");
        for get in gets {
            let url = get["url"]
                .as_str()
                .unwrap_or_else(|| panic!("{id}: no url"));
            assert!(
                url.starts_with("https://archive.org/download/ps2_sdks/"),
                "{id}: {url}"
            );
            let sha = get["sha256"]
                .as_str()
                .unwrap_or_else(|| panic!("{id}: no sha256"));
            assert!(
                sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "{id}: sha256 {sha}"
            );
        }
    }
    assert_eq!(found, 41, "sdk entries");
}
