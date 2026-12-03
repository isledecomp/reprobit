//! The MCP tool table: each tool, the command words it runs, and how its arguments become a
//! command line.

/// How a tool argument reaches the command line.
#[derive(Clone, Copy)]
pub(super) enum Arg {
    /// The positional project directory.
    Dir,
    /// A positional value or values.
    Positional,
    /// `--name value`, repeated for arrays.
    Flag,
    /// `--name` when true.
    Switch,
}

/// `(tool, command words, description, [(argument, kind, json type, required, description)])`.
pub(super) type Spec = (
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static [(&'static str, Arg, &'static str, bool, &'static str)],
);

const DIR: (&str, Arg, &str, bool, &str) = (
    "dir",
    Arg::Dir,
    "string",
    false,
    "Absolute project path; default: the server's working directory.",
);

pub(super) const TOOLS: &[Spec] = &[
    (
        "status",
        &["status"],
        "What is ready in a project and the next thing to do.",
        &[DIR],
    ),
    (
        "progress",
        &["progress"],
        "Matched and total functions per unit from the latest project-wide score; builds nothing.",
        &[DIR],
    ),
    (
        "setup",
        &["setup"],
        "Install the project's compiler and tools, and pin them in reprobit.lock.",
        &[DIR],
    ),
    ("build", &["build"], "Incremental developer build.", &[DIR]),
    (
        "verify",
        &["verify"],
        "Cold build and literal comparison of every target; writes the trust report.",
        &[DIR],
    ),
    (
        "diff",
        &["diff"],
        "Where the last build differs from the references.",
        &[DIR],
    ),
    (
        "repair",
        &["repair"],
        "After a source edit, drop each saved prelude the build no longer needs.",
        &[DIR],
    ),
    (
        "score",
        &["score"],
        "Grade functions exact, reloc, different, or missing: two objects, or every step with a reference-object.",
        &[
            (
                "reference",
                Arg::Positional,
                "string",
                false,
                "Object holding the original functions; give built too.",
            ),
            (
                "built",
                Arg::Positional,
                "string",
                false,
                "Object the build wrote.",
            ),
            (
                "dir",
                Arg::Flag,
                "string",
                false,
                "Absolute project path, when no objects are given.",
            ),
            (
                "symbol",
                Arg::Flag,
                "array",
                false,
                "Functions to grade; default every function.",
            ),
            (
                "regressions",
                Arg::Switch,
                "boolean",
                false,
                "Pass unless a function recorded in reprobit.matched stopped matching.",
            ),
            (
                "forget",
                Arg::Switch,
                "boolean",
                false,
                "Drop graded functions that no longer match from reprobit.matched.",
            ),
        ],
    ),
    (
        "locate",
        &["locate"],
        "Find each function of library archives or objects in a linked binary, relocations aside: found, ambiguous, or absent.",
        &[
            (
                "binary",
                Arg::Positional,
                "string",
                true,
                "Absolute path of the linked binary.",
            ),
            (
                "libraries",
                Arg::Positional,
                "array",
                true,
                "Absolute paths of ar archives or objects.",
            ),
            (
                "all",
                Arg::Switch,
                "boolean",
                false,
                "Also list members with no function placed.",
            ),
        ],
    ),
    (
        "behave",
        &["behave"],
        "Run behaviour checks: each [[check]] command against a target's reference and artifact; exit and output must agree.",
        &[
            DIR,
            (
                "check",
                Arg::Flag,
                "array",
                false,
                "Check ids to run; default all.",
            ),
        ],
    ),
    (
        "objdiff",
        &["objdiff"],
        "Write objdiff.json from each step's reference-object, for objdiff and objdiff-cli report.",
        &[DIR],
    ),
    (
        "grind",
        &["grind"],
        "Search declaration-only preludes until one function matches a reference object.",
        &[
            DIR,
            ("step", Arg::Flag, "string", true, "Compile step id."),
            ("symbol", Arg::Flag, "string", true, "Function symbol."),
            (
                "reference_object",
                Arg::Flag,
                "string",
                false,
                "Reference object path; default the step's reference-object.",
            ),
            (
                "family",
                Arg::Flag,
                "array",
                false,
                "Families: shape, pad, forward, extern, registers, or an add-on id.",
            ),
            (
                "limit",
                Arg::Flag,
                "integer",
                false,
                "Most candidates past the current one; default 64.",
            ),
            (
                "stall",
                Arg::Flag,
                "integer",
                false,
                "Most candidates in a row that do not lower the distance; default 32.",
            ),
            (
                "timeout",
                Arg::Flag,
                "integer",
                false,
                "Most seconds; default 600.",
            ),
            (
                "addon_budget",
                Arg::Flag,
                "integer",
                false,
                "Most Lua instructions one add-on call runs; default 200000000.",
            ),
            (
                "addon_memory",
                Arg::Flag,
                "integer",
                false,
                "Most MiB one add-on call holds; default 256.",
            ),
            (
                "addon_timeout",
                Arg::Flag,
                "integer",
                false,
                "Most seconds one add-on call runs; default 30.",
            ),
            (
                "accept",
                Arg::Switch,
                "boolean",
                false,
                "Save the match into reprobit.toml unless another function stops matching.",
            ),
        ],
    ),
    (
        "flags",
        &["flags"],
        "Sweep a compile step's flags one change at a time until one function matches; with accept, saves the change if the unit keeps its matches.",
        &[
            DIR,
            ("step", Arg::Flag, "string", true, "Compile step id."),
            ("symbol", Arg::Flag, "string", true, "Function symbol."),
            (
                "reference_object",
                Arg::Flag,
                "string",
                false,
                "Reference object path; default the step's reference-object.",
            ),
            (
                "flag",
                Arg::Flag,
                "array",
                false,
                "Flags to try adding; default the compiler's catalog flags.",
            ),
            (
                "limit",
                Arg::Flag,
                "integer",
                false,
                "Most changes past the step as it is; default 64.",
            ),
            (
                "stall",
                Arg::Flag,
                "integer",
                false,
                "Most changes in a row that do not lower the distance; default 32.",
            ),
            (
                "timeout",
                Arg::Flag,
                "integer",
                false,
                "Most seconds; default 600.",
            ),
            (
                "accept",
                Arg::Switch,
                "boolean",
                false,
                "Save the change into reprobit.toml unless another function stops matching.",
            ),
        ],
    ),
    (
        "triage",
        &["triage"],
        "The functions worth a worker's time next: twins of matched functions, then near misses, then the rest, each with its reason and attempts left.",
        &[
            DIR,
            (
                "limit",
                Arg::Flag,
                "integer",
                false,
                "Most functions to list; total counts them all.",
            ),
        ],
    ),
    (
        "claim",
        &["claim"],
        "Claim the next function triage lists, or the one named, with its source, reference assembly, data, callers, twin, and earlier attempts. Claims never collide.",
        &[
            DIR,
            (
                "unit",
                Arg::Flag,
                "string",
                false,
                "The function's compile step id; default any.",
            ),
            (
                "name",
                Arg::Flag,
                "string",
                false,
                "The function; default the first one triage lists that no claim holds.",
            ),
            (
                "timeout",
                Arg::Flag,
                "integer",
                false,
                "Seconds the claim holds.",
            ),
            (
                "attempts",
                Arg::Flag,
                "integer",
                false,
                "Attempts allowed in all; raise to hand on a stopped function.",
            ),
            (
                "stall",
                Arg::Flag,
                "integer",
                false,
                "Attempts in a row without progress before a stop.",
            ),
        ],
    ),
    (
        "submit",
        &["submit"],
        "Compile a source for a claimed function in the claim's own stage: verdict exact, reloc, near, different, missing, error, repeat, stop, or broke (the function matches but another matched one broke); others lists the unit's other functions it broke or fixed.",
        &[
            DIR,
            ("claim", Arg::Flag, "string", true, "The id claim returned."),
            (
                "source",
                Arg::Flag,
                "string",
                true,
                "Absolute path of the unit's whole source file, as rewritten.",
            ),
            (
                "as",
                Arg::Flag,
                "string",
                false,
                "Project-relative tree path to stage the source at, in place of the file there; default the step's own source. The tree is never written.",
            ),
        ],
    ),
    (
        "tool_list",
        &["tool", "list"],
        "Search the tool and compiler catalog.",
        &[
            (
                "filter",
                Arg::Positional,
                "string",
                false,
                "Text in id, summary, or tags.",
            ),
            (
                "installed",
                Arg::Switch,
                "boolean",
                false,
                "Only installed tools.",
            ),
            (
                "kind",
                Arg::Flag,
                "string",
                false,
                "compiler, tool, runtime, sdk, or addon.",
            ),
        ],
    ),
    (
        "tool_info",
        &["tool", "info"],
        "One catalog entry and its install state.",
        &[("id", Arg::Positional, "string", true, "Tool id.")],
    ),
    (
        "tool_install",
        &["tool", "install"],
        "Download, check, and unpack tools.",
        &[("ids", Arg::Positional, "array", true, "Tool ids.")],
    ),
    (
        "tool_remove",
        &["tool", "remove"],
        "Delete installed tools.",
        &[("ids", Arg::Positional, "array", true, "Tool ids.")],
    ),
    (
        "space",
        &["space"],
        "Disk held by tools, downloads, runner images, and the project's state; marks what gc frees.",
        &[
            DIR,
            (
                "keep_days",
                Arg::Flag,
                "integer",
                false,
                "Idle days before a step-cache entry is reclaimable.",
            ),
        ],
    ),
    (
        "gc",
        &["gc"],
        "Free disk: downloads, dropped tool versions, project scratch, idle step-cache entries.",
        &[
            DIR,
            (
                "keep_days",
                Arg::Flag,
                "integer",
                false,
                "Keep step-cache entries used within this many days.",
            ),
            (
                "images",
                Arg::Switch,
                "boolean",
                false,
                "Also remove superseded runner images.",
            ),
            (
                "dry_run",
                Arg::Switch,
                "boolean",
                false,
                "List what would go; remove nothing.",
            ),
        ],
    ),
    (
        "schema",
        &["schema"],
        "JSON Schema for reprobit.toml (project) or the catalog.",
        &[(
            "name",
            Arg::Positional,
            "string",
            true,
            "project or catalog.",
        )],
    ),
];
