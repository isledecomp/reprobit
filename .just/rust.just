# Managed by bedrock. Put project recipes in project.just.

set shell := ["bash", "-euo", "pipefail", "-c"]
set working-directory := ".."

# The crates Cargo compiles and the tests libtest runs at once; see BEDROCK_JOBS in the justfile.
jobs := env("BEDROCK_RUST_JOBS", env("BEDROCK_JOBS", "4"))
export CARGO_BUILD_JOBS := env("CARGO_BUILD_JOBS", jobs)
export RUST_TEST_THREADS := env("RUST_TEST_THREADS", jobs)
# The Cargo features check, lint and test build: every one unless BEDROCK_RUST_FEATURES is set,
# for features that exclude each other. Empty builds the defaults; `export
# BEDROCK_RUST_FEATURES := "--features a"` in project.just picks others. The shell reads it, as a
# module's env() does not see an export from project.just.
# rustc and the cc crate read the Apple floors from these; rustc's own defaults sit below
# them. iOS 15 is the oldest Xcode 26 and later build for.
export MACOSX_DEPLOYMENT_TARGET := env("MACOSX_DEPLOYMENT_TARGET", "13.0")
export IPHONEOS_DEPLOYMENT_TARGET := env("IPHONEOS_DEPLOYMENT_TARGET", "15.0")

# `kache init` sets the wrapper for this user, not this repo, skips the steps already done,
# and leaves shell startup files alone. Cargo runs the wrapper by name, so setup stops first
# when kache is off PATH. uv runs the pinned lizard that bedrock guard bounds file length with.
[doc("Install the rust-toolchain.toml toolchain, cargo-deny, and kache, and route Cargo through kache.")]
setup:
    if ! command -v uvx >/dev/null && ! command -v pipx >/dev/null; then brew install uv; fi
    rustup toolchain install --no-self-update
    if [[ "$(cargo deny --version 2>/dev/null || true)" != "cargo-deny 0.22.2" ]]; then cargo install --locked cargo-deny@0.22.2; fi
    if [[ "$(kache --version 2>/dev/null || true)" != "kache 2.4.0" ]]; then cargo install --locked kache@2.4.0; fi
    @command -v kache >/dev/null || { echo "kache is in ${CARGO_HOME:-$HOME/.cargo}/bin, which is not on PATH: add it, then run just setup again" >&2; exit 1; }
    kache init --yes --no-shell

# Format the Rust code.
format: hold
    cargo fmt --all

# Fail if the Rust code is not formatted. The pre-commit hook checks only the staged files,
# which rustfmt reads with the edition rustfmt.toml sets; a full run formats each crate.
format-check: hold
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ "${BEDROCK_FILES:-}" == staged ]]; then
        just rust::files | xargs -0 -r rustfmt --check
    else
        cargo fmt --all --check
    fi

# Build every target without running anything.
typecheck: hold
    cargo check --workspace --all-targets ${BEDROCK_RUST_FEATURES---all-features} --locked

# `bedrock init rust:lib@ios,android` writes the targets; rustup installs them with the
# toolchain. Android links with the NDK's clang, which must be on PATH.
[doc("Build the workspace for each target rust-toolchain.toml lists.")]
build-targets: hold
    #!/usr/bin/env bash
    set -euo pipefail
    targets=$(sed -n 's/^targets *= *\[\(.*\)\]/\1/p' rust-toolchain.toml | tr -d '" ' | tr ',' ' ')
    for target in ${targets}; do
        cargo build --workspace --locked --target "${target}"
    done

# Run Clippy, the rustdoc lints, and cargo-deny.
lint: hold
    cargo clippy --workspace --all-targets ${BEDROCK_RUST_FEATURES---all-features} --locked -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace ${BEDROCK_RUST_FEATURES---all-features} --locked --no-deps
    @{{ quote(replace(just_executable(), '\', '/')) }} rust::deny

# Move inline test modules to tests.rs and apply Clippy's fixes.
lint-fix: hold
    {{ quote(replace(just_executable(), '\', '/')) }} bedrock guard rust --fix
    cargo clippy --fix --allow-dirty --allow-staged --workspace --all-targets ${BEDROCK_RUST_FEATURES---all-features}
    cargo fmt --all

# Run the tests.
test: hold
    cargo test --workspace ${BEDROCK_RUST_FEATURES---all-features} --locked

# Report inline tests, suppressions, members that skip the workspace lints, and drift.
guard:
    {{ quote(replace(just_executable(), '\', '/')) }} bedrock guard rust

# Run every Rust check CI runs.
verify: format-check typecheck lint guard test

# The Rust check the pre-commit hook runs: formatting only, so a commit stays
# fast. CI runs `verify`, which lints, type-checks, guards, and tests.
pre-commit: format-check

[private]
files:
    {{ quote(replace(just_executable(), '\', '/')) }} files '*.rs'

[private]
deny:
    #!/usr/bin/env bash
    set -euo pipefail
    if command -v cargo-deny >/dev/null; then
        # No licenses check: a license binds the humans who take code, not
        # the agents that write it, so every dependency license is allowed.
        exec cargo deny check advisories bans sources
    elif [[ -n "${CI:-}" ]]; then
        echo "cargo-deny is not installed" >&2
        exit 1
    fi
    echo "Skipped cargo-deny: it is not installed. Run just setup; CI runs it."

# Takes one of the machine's check slots for this run; see `hold-slot` in the justfile.
[private]
hold:
    @{{ quote(replace(just_executable(), '\', '/')) }} hold-slot "$PPID"
