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
/// PROOF-1.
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

/// TEMPLATE-1: a template is a set of files pinned by SHA-256, each the shipped file, with a
/// `reprobit.toml` skeleton and a `template.toml`, and no executable.
#[test]
fn template_1_every_template_file_is_pinned_by_sha_256() {
    use sha2::{Digest, Sha256};

    let catalog = catalog();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/templates");
    let mut found = 0;
    for (id, tool) in tools(&catalog) {
        if tool.get("kind").and_then(|kind| kind.as_str()) != Some("template") {
            continue;
        }
        found += 1;
        assert!(tool.get("bin").is_none(), "{id}: a template has no bin");
        let verify = tool
            .get("verify")
            .and_then(|verify| verify.as_table())
            .unwrap_or_else(|| panic!("{id}: no verify"));
        for name in ["reprobit.toml", "template.toml"] {
            assert!(verify.contains_key(name), "{id}: {name} is not pinned");
        }
        let gets = tool
            .get("get")
            .and_then(|get| get.as_array())
            .unwrap_or_else(|| panic!("{id}: no get"));
        for (name, pin) in verify {
            let bytes = fs::read(root.join(id).join(name))
                .unwrap_or_else(|error| panic!("{id}: catalog/templates/{id}/{name}: {error}"));
            let digest = hex::encode(Sha256::digest(bytes));
            assert_eq!(pin.as_str(), Some(digest.as_str()), "{id}/{name}: pin");
            let fetch = gets
                .iter()
                .find(|fetch| fetch.get("as").and_then(|name| name.as_str()) == Some(name))
                .unwrap_or_else(|| panic!("{id}: no fetch for {name}"));
            assert_eq!(
                fetch.get("sha256").and_then(|sha| sha.as_str()),
                Some(digest.as_str()),
                "{id}/{name}: fetch sha256"
            );
        }
    }
    assert!(found >= 2, "{found} templates in the catalog");
}

/// TEMPLATE-5: the shipped PS2 templates name a catalog compiler and a step that compiles one
/// source, with the flags and environment each compiler needs.
#[test]
fn template_5_shipped_ps2_templates_are_projects_with_catalog_compiler() {
    let catalog = catalog();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/templates");
    for id in ["ps2-mwccps2-cpp", "ps2-prodg-eegcc"] {
        assert_eq!(
            tools(&catalog)[id]["kind"].as_str(),
            Some("template"),
            "{id}: not a template in the catalog"
        );
        let skeleton: Table = fs::read_to_string(root.join(id).join("reprobit.toml"))
            .unwrap_or_else(|error| panic!("{id}: {error}"))
            .parse()
            .unwrap_or_else(|error| panic!("{id}: reprobit.toml: {error}"));
        let compiler = skeleton["toolchain"]["compiler"]
            .as_str()
            .expect("compiler");
        // A compiler is a `kind = "compiler"` tool or a member of the decomp.me collection.
        let listed = tools(&catalog)
            .get(compiler)
            .is_some_and(|tool| tool["kind"].as_str() == Some("compiler"))
            || compiler
                .strip_prefix("decompme/")
                .and_then(|member| member.split_once('/'))
                .is_some_and(|(platform, name)| {
                    catalog["collections"]["decompme"]["platforms"][platform]
                        .as_array()
                        .is_some_and(|names| names.iter().any(|found| found.as_str() == Some(name)))
                });
        assert!(listed, "{id}: {compiler} is not a catalog compiler");
        assert!(skeleton.contains_key("paths"), "{id}: no [paths]");
        let step = &skeleton["step"][0];
        assert!(step["inputs"].is_array(), "{id}: step has no inputs");
        assert!(step["outputs"].is_array(), "{id}: step has no outputs");
        let args: Vec<&str> = step["args"]
            .as_array()
            .expect("args")
            .iter()
            .filter_map(|arg| arg.as_str())
            .collect();
        if id == "ps2-prodg-eegcc" {
            assert!(
                args.contains(&"-O2") && args.contains(&"-G0"),
                "{id}: {args:?}"
            );
        }
    }
}

/// The `reprobit.toml` skeleton of the shipped template `id`.
fn skeleton(id: &str) -> Table {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/templates");
    fs::read_to_string(root.join(id).join("reprobit.toml"))
        .unwrap_or_else(|error| panic!("{id}: {error}"))
        .parse()
        .unwrap_or_else(|error| panic!("{id}: reprobit.toml: {error}"))
}

/// TEMPLATE-7: both PS2 templates give the PS2 type sizes for `rbit tidy`.
#[test]
fn template_7_ps2_templates_give_ps2_type_sizes() {
    let want = [
        ("char", 1),
        ("bool", 1),
        ("short", 2),
        ("int", 4),
        ("long", 4),
        ("float", 4),
        ("double", 8),
        ("long long", 8),
        ("pointer", 4),
    ];
    for id in ["ps2-mwccps2-cpp", "ps2-prodg-eegcc"] {
        let skeleton = skeleton(id);
        let sizes = skeleton["tidy"]["sizes"]
            .as_table()
            .unwrap_or_else(|| panic!("{id}: no [tidy.sizes]"));
        assert_eq!(sizes.len(), want.len(), "{id}: {sizes:?}");
        for (key, size) in want {
            assert_eq!(sizes[key].as_integer(), Some(size), "{id}: {key}");
        }
    }
}

/// TEMPLATE-8: the mwccps2 template hooks sources through the `mwccps2` add-on and sets no
/// `MWCIncludes` of its own.
#[test]
fn template_8_mwccps2_template_hooks_sources() {
    let catalog = catalog();
    let skeleton = skeleton("ps2-mwccps2-cpp");
    let named = |value: &toml::Value| {
        value
            .as_array()
            .is_some_and(|list| list.iter().any(|id| id.as_str() == Some("mwccps2")))
    };
    assert!(named(&skeleton["hooks"]["source"]), "hooks.source");
    assert!(named(&skeleton["toolchain"]["tools"]), "toolchain.tools");
    assert_eq!(tools(&catalog)["mwccps2"]["kind"].as_str(), Some("addon"));
    for step in skeleton["step"].as_array().expect("steps") {
        assert!(
            step.get("env")
                .and_then(|env| env.get("MWCIncludes"))
                .is_none(),
            "step sets MWCIncludes"
        );
    }
}

/// TEMPLATE-9: the `ProDG` template names the compiler its game code builds with, and its notes
/// name the one its library units use.
#[test]
fn template_9_prodg_template_names_game_compiler_and_notes_library_compiler() {
    let skeleton = skeleton("ps2-prodg-eegcc");
    assert_eq!(
        skeleton["toolchain"]["compiler"].as_str(),
        Some("decompme/ps2/ee-gcc2.95.3-136")
    );
    let notes = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../catalog/templates/ps2-prodg-eegcc/NOTES.md");
    let notes = fs::read_to_string(notes).expect("NOTES.md");
    assert!(notes.contains("ee-gcc2.9-991111"), "NOTES.md");
}

/// TEMPLATE-12: the `ProDG` template compiles to assembly and assembles with `ps2eeas`, which
/// keeps the `nop` after `mtc1` that the compiler package's own assembler drops.
#[test]
fn template_12_prodg_template_assembles_with_ps2eeas() {
    const PACKAGE: &str = "decompme/ps2/ee-gcc2.95.2-273a";
    let skeleton = skeleton("ps2-prodg-eegcc");
    let listed = skeleton["toolchain"]["tools"]
        .as_array()
        .expect("toolchain.tools");
    assert!(listed.iter().any(|tool| tool.as_str() == Some(PACKAGE)));
    let steps = skeleton["step"].as_array().expect("steps");
    let strings = |step: &toml::Value, key: &str| -> Vec<String> {
        step[key]
            .as_array()
            .expect(key)
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    let compile = strings(&steps[0], "args");
    assert!(compile.iter().any(|arg| arg == "-S"), "{compile:?}");
    assert!(compile.iter().any(|arg| arg == "-O2"), "{compile:?}");
    assert!(!compile.iter().any(|arg| arg == "-c"), "{compile:?}");
    let assembly = strings(&steps[0], "outputs");
    assert!(
        assembly
            .iter()
            .all(|out| Path::new(out).extension().is_some_and(|ext| ext == "s")),
        "{assembly:?}"
    );
    let assemble = steps
        .iter()
        .find(|step| step["program"].as_str() == Some("decompme/ps2/ee-gcc2.95.2-273a:ps2eeas"))
        .expect("a ps2eeas step");
    let inputs = strings(assemble, "inputs");
    for out in &assembly {
        assert!(inputs.contains(&format!("build/{out}")), "{inputs:?}");
    }
    assert!(
        strings(assemble, "outputs")
            .iter()
            .all(|out| Path::new(out).extension().is_some_and(|ext| ext == "o"))
    );
}

/// TEMPLATE-13: the ProDG template hooks the MIPS ELF verdict, so call targets are checked.
#[test]
fn template_13_prodg_template_hooks_mips_elf_verdict() {
    assert_hooks_mips_elf_verdict("ps2-prodg-eegcc");
}

/// TEMPLATE-14: the mwccps2 template hooks the MIPS ELF verdict beside its source hook.
#[test]
fn template_14_mwccps2_template_hooks_mips_elf_verdict() {
    let skeleton = assert_hooks_mips_elf_verdict("ps2-mwccps2-cpp");
    assert_eq!(
        skeleton["hooks"]["source"],
        toml::Value::from(vec!["mwccps2"]),
        "{skeleton}"
    );
}

/// Asserts `template` lists `mips-elf-verdict` in `toolchain.tools` and `hooks.verdict`.
fn assert_hooks_mips_elf_verdict(template: &str) -> Table {
    let skeleton = skeleton(template);
    let lists = |value: &toml::Value| {
        value
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some("mips-elf-verdict")))
    };
    assert!(lists(&skeleton["toolchain"]["tools"]), "{skeleton}");
    let verdict = skeleton
        .get("hooks")
        .and_then(|hooks| hooks.get("verdict"))
        .expect("hooks.verdict");
    assert!(lists(verdict), "{verdict}");
    skeleton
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
