//! Malformed input never crashes `rbit`: a corrupt object, binary or project file ends in a
//! typed exit code (0, 1 or 2), never a panic or a signal.

use super::{Run, World};

/// Bytes a parser meets in the field: nothing, text, a cut-off header of each format, and noise.
const HOSTILE: [(&str, &[u8]); 6] = [
    ("empty", b""),
    ("text", b"not a binary at all\n"),
    ("elf-cut", b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00"),
    ("pe-cut", b"MZ\x90\x00\x03\x00\x00\x00\x04\x00"),
    (
        "coff-cut",
        b"\x4c\x01\x03\x00\x00\x00\x00\x00\xff\xff\xff\xff",
    ),
    ("noise", &[0xA5; 4096]),
];

fn survived(run: &Run, what: &str) {
    assert!(
        matches!(run.code, 0..=2) && !run.stderr.contains("panicked"),
        "{what}: exit {} {}\n{}",
        run.code,
        run.json,
        run.stderr
    );
}

#[test]
fn a_corrupt_object_or_binary_never_crashes_a_command() {
    let world = World::new();
    for (name, bytes) in HOSTILE {
        std::fs::write(world.project().join(format!("{name}.bin")), bytes).expect("fixture");
        let file = format!("{name}.bin");
        for args in [
            vec!["scan", file.as_str()],
            vec!["score", file.as_str(), file.as_str()],
            vec!["score", "reference/app.bin", file.as_str()],
            vec!["locate", file.as_str(), file.as_str()],
            vec!["locate", "reference/app.bin", file.as_str()],
        ] {
            survived(&world.rbit(&args), &format!("{args:?}"));
        }
    }
}

#[test]
fn a_corrupt_project_file_is_a_typed_error() {
    let world = World::new();
    for (name, bytes) in HOSTILE {
        std::fs::write(world.project().join("reprobit.toml"), bytes).expect("fixture");
        for command in ["status", "verify", "build", "diff", "score"] {
            let run = world.rbit(&[command]);
            survived(&run, &format!("{command} on {name}"));
            if run.code == 2 {
                assert!(
                    run.json["kind"].is_string() && run.json["retryable"].is_boolean(),
                    "{command} on {name}: untyped error {}",
                    run.json
                );
            }
        }
    }
}
