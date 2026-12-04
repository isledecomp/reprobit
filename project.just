# The lua54 and luau features exclude each other, so the shared Rust recipes build the
# defaults rather than --all-features.
export BEDROCK_RUST_FEATURES := ""

# Copy the universal skills from plugins/reprobit into each harness plugin. Harness plugins
# ship their own copies because a plugin installs as one self-contained folder; skills only a
# harness has, such as reprobit-team, stay as they are.
[doc("Copy the universal ReproBit skills into each harness plugin.")]
plugins-sync:
    for plugin in plugins/reprobit-*/; do \
      for skill in plugins/reprobit/skills/*/; do \
        rsync -a --delete "$skill" "$plugin/skills/$(basename "$skill")/"; \
      done; \
    done

# mlua links one Lua per build, so the `luau` feature replaces the default `lua54`; see
# docs/decisions.md. A separate target directory keeps the Lua 5.4 build's cache.
[doc("Test the Lua add-on host built on Luau instead of Lua 5.4.")]
luau-test:
    CARGO_TARGET_DIR=target/luau cargo test --locked -p reprobit --no-default-features --features mcp,luau --bin rbit -- script:: addon::
