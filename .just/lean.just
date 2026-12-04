# Managed by bedrock. Builds, lints, and tests the Lean code. Put project recipes in
# project.just.

set shell := ["bash", "-euo", "pipefail", "-c"]
set working-directory := ".."

# elan reads lean-toolchain and installs the toolchain it names the first time Lake runs.
# Without Homebrew it names what to install; CI installs elan through lean-action.
[doc("Install elan, which installs the Lean toolchain lean-toolchain pins on first use.")]
setup:
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="${HOME}/.elan/bin:${PATH}"
    if ! command -v lake >/dev/null; then
        if command -v brew >/dev/null; then
            brew install elan-init
        else
            echo "install elan: https://lean-lang.org/install/" >&2
            exit 1
        fi
    fi
    if [[ -f lean-toolchain ]]; then elan toolchain install "$(<lean-toolchain)"; fi

# Lean has no standard formatter, so there is nothing to format.
format:
    @:

# Lean has no standard formatter, so there is nothing to check.
format-check:
    @:

# Build with every warning an error and every linter on, as lakefile.toml sets in
# `leanOptions`, so `sorry` and an unused variable fail it.
typecheck: hold
    lake build

# The build runs the linters, so linting is the type check.
lint: typecheck

# Lean has no fixes to apply and no formatter, so this does nothing.
lint-fix: format

# Run the `testDriver` lakefile.toml names: an executable whose nonzero exit fails.
test: hold
    lake test

# Report the proof holes the build cannot see: `sorry`, `admit`, and `axiom` without a reason.
guard:
    {{ quote(replace(just_executable(), '\', '/')) }} bedrock guard lean

# Run every Lean check CI runs.
verify: format-check typecheck guard test

# The Lean check the pre-commit hook runs: formatting only, and Lean has no
# formatter, so a commit stays fast. CI runs `verify`, which builds, guards, and tests.
pre-commit: format-check

# Takes one of the machine's check slots for this run; see `hold-slot` in the justfile.
[private]
hold:
    @{{ quote(replace(just_executable(), '\', '/')) }} hold-slot "$PPID"
