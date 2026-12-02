//! PROOF-5: `equivalent` grades a build whose bytes differ from its reference's.

use std::path::Path;

use serde_json::Value;

use super::{addon, object};

/// `mov eax, [esp+4]`
const LOAD_EAX: [u8; 4] = [0x8b, 0x44, 0x24, 0x04];
/// `add eax, 0x100` in the `81 /0` form.
const ADD_LONG: [u8; 6] = [0x81, 0xc0, 0x00, 0x01, 0x00, 0x00];
/// `add eax, 0x100` in the short `05` form.
const ADD_SHORT: [u8; 5] = [0x05, 0x00, 0x01, 0x00, 0x00];
/// `add eax, 0x200`
const ADD_OTHER: [u8; 5] = [0x05, 0x00, 0x02, 0x00, 0x00];
/// `test eax, eax`
const TEST: [u8; 2] = [0x85, 0xc0];
/// `jz` past the next one-byte instruction, with a 32-bit offset.
const JZ_NEAR: [u8; 6] = [0x0f, 0x84, 0x01, 0x00, 0x00, 0x00];
/// `jz` past the next one-byte instruction, with an 8-bit offset.
const JZ_SHORT: [u8; 2] = [0x74, 0x01];
/// `jz` to the next instruction.
const JZ_NEXT: [u8; 2] = [0x74, 0x00];
/// `dec eax`
const DEC: [u8; 1] = [0x48];
/// `mov edx, [esp+4]`
const LOAD_EDX: [u8; 4] = [0x8b, 0x54, 0x24, 0x04];
/// `mov ecx, [esp+4]`
const LOAD_ECX: [u8; 4] = [0x8b, 0x4c, 0x24, 0x04];
/// `add edx, edx`
const DOUBLE_EDX: [u8; 2] = [0x03, 0xd2];
/// `add ecx, ecx`
const DOUBLE_ECX: [u8; 2] = [0x03, 0xc9];
/// `mov eax, edx`
const RETURN_EDX: [u8; 2] = [0x8b, 0xc2];
/// `mov eax, ecx`
const RETURN_ECX: [u8; 2] = [0x8b, 0xc1];
/// `mov edx, 0`, so the caller sees `edx` alike after either rename.
const CLEAR_EDX: [u8; 5] = [0xba, 0, 0, 0, 0];
/// `mov eax, [g]`, its address the relocated field at offset 1.
const LOAD_GLOBAL: [u8; 5] = [0xa1, 0, 0, 0, 0];
const RET: [u8; 1] = [0xc3];

/// A function as its code and the offsets of its relocated fields.
type Function<'a> = (&'a [&'a [u8]], &'a [u64]);

/// The verdict on `_f` in `built` against `reference`, each given as code and relocated
/// offsets.
fn verdict(built: Function<'_>, reference: Function<'_>) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), built, reference, "_f");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run(
    dir: &Path,
    built: Function<'_>,
    reference: Function<'_>,
    symbol: &str,
) -> std::process::Output {
    let built = object(dir, "built.obj", built.0, built.1, None);
    let reference = object(dir, "reference.obj", reference.0, reference.1, None);
    addon(&[
        "equivalent",
        built.to_str().unwrap(),
        reference.to_str().unwrap(),
        symbol,
    ])
}

fn equivalent(value: &Value) -> bool {
    value["equivalent"].as_bool().unwrap()
}

#[test]
fn equivalent_accepts_another_encoding_of_the_same_instructions() {
    let add = verdict(
        (&[&LOAD_EAX, &ADD_LONG, &RET], &[]),
        (&[&LOAD_EAX, &ADD_SHORT, &RET], &[]),
    );
    let branch = verdict(
        (&[&LOAD_EAX, &TEST, &JZ_NEAR, &DEC, &RET], &[]),
        (&[&LOAD_EAX, &TEST, &JZ_SHORT, &DEC, &RET], &[]),
    );
    assert!(equivalent(&add), "{add}");
    assert!(equivalent(&branch), "{branch}");
}

#[test]
fn equivalent_accepts_a_consistent_register_rename() {
    let value = verdict(
        (
            &[&LOAD_EDX, &DOUBLE_EDX, &RETURN_EDX, &CLEAR_EDX, &RET],
            &[],
        ),
        (
            &[&LOAD_ECX, &DOUBLE_ECX, &RETURN_ECX, &CLEAR_EDX, &RET],
            &[],
        ),
    );
    assert!(equivalent(&value), "{value}");
}

#[test]
fn equivalent_refuses_a_build_that_computes_something_else() {
    let cases: [(&str, Function<'_>, Function<'_>); 4] = [
        (
            "immediate",
            (&[&LOAD_EAX, &ADD_LONG, &RET], &[]),
            (&[&LOAD_EAX, &ADD_OTHER, &RET], &[]),
        ),
        (
            "branch target",
            (&[&LOAD_EAX, &TEST, &JZ_SHORT, &DEC, &RET], &[]),
            (&[&LOAD_EAX, &TEST, &JZ_NEXT, &DEC, &RET], &[]),
        ),
        (
            "relocation",
            (&[&LOAD_GLOBAL, &RET], &[1]),
            (&[&LOAD_GLOBAL, &RET], &[]),
        ),
        (
            "read of a renamed register",
            (
                &[&LOAD_EDX, &DOUBLE_EDX, &RETURN_EDX, &CLEAR_EDX, &RET],
                &[],
            ),
            (
                &[&LOAD_ECX, &DOUBLE_ECX, &RETURN_EDX, &CLEAR_EDX, &RET],
                &[],
            ),
        ),
    ];
    for (name, built, reference) in cases {
        let value = verdict(built, reference);
        assert!(!equivalent(&value), "{name}: {value}");
        assert!(value["reason"].is_string(), "{name}: {value}");
    }
}

#[test]
fn equivalent_fails_on_a_symbol_the_build_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(
        dir.path(),
        (&[&LOAD_EAX, &RET], &[]),
        (&[&LOAD_EAX, &RET], &[]),
        "_h",
    );
    assert!(!output.status.success(), "{output:?}");
}
