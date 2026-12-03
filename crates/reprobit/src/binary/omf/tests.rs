//! DECODE-5 to DECODE-7 at the reader. The `THEADR`, `LNAMES`, `SEGDEF`, `PUBDEF` and
//! `LIDATA` bytes are the examples of the TIS Portable Formats Specification 1.1; the
//! `EXTDEF`, `LEDATA` and `FIXUPP` records are assembled from its field layouts.

use super::*;

/// "hello.c" as the specification prints it.
const THEADR_HELLO: &[u8] = &[
    0x80, 0x09, 0x00, 0x07, b'h', b'e', b'l', b'l', b'o', b'.', b'c', 0xcb,
];

/// The names "", CODE, DATA, STACK, _DATA, _STACK and _TEXT, in that order.
const LNAMES: &[u8] = &[
    0x96, 0x25, 0x00, 0x00, 0x04, 0x43, 0x4f, 0x44, 0x45, 0x04, 0x44, 0x41, 0x54, 0x41, 0x05, 0x53,
    0x54, 0x41, 0x43, 0x4b, 0x05, 0x5f, 0x44, 0x41, 0x54, 0x41, 0x06, 0x5f, 0x53, 0x54, 0x41, 0x43,
    0x4b, 0x05, 0x5f, 0x54, 0x45, 0x58, 0x54, 0x8b,
];

/// A byte-aligned public segment `_TEXT` of class `CODE`, 0x11 bytes long.
const SEGDEF_TEXT: &[u8] = &[0x98, 0x07, 0x00, 0x28, 0x11, 0x00, 0x07, 0x02, 0x01, 0x1e];

/// The public name GAMMA at offset 2 of segment 1.
const PUBDEF_GAMMA: &[u8] = &[
    0x90, 0x0c, 0x00, 0x00, 0x01, 0x05, b'G', b'A', b'M', b'M', b'A', 0x02, 0x00, 0x00, 0xf9,
];

/// `10 dup('ALPHA','BETA')` into segment 1 at offset 0.
const LIDATA_ALPHA_BETA: &[u8] = &[
    0xa2, 0x1b, 0x00, 0x01, 0x00, 0x00, 0x0a, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x05, 0x41,
    0x4c, 0x50, 0x48, 0x41, 0x01, 0x00, 0x00, 0x00, 0x04, 0x42, 0x45, 0x54, 0x41, 0xa9,
];

/// A record of `kind` with `body` and its checksum.
fn record(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = u16::try_from(body.len() + 1).expect("length");
    let mut bytes = vec![kind];
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(body);
    let sum = bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes.push(0u8.wrapping_sub(sum));
    bytes
}

/// `EXTDEF` of `names`.
fn extdef(names: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for name in names {
        body.push(u8::try_from(name.len()).expect("name"));
        body.extend_from_slice(name.as_bytes());
        body.push(0);
    }
    record(0x8c, &body)
}

/// `LEDATA` of `data` at `offset` of segment 1.
fn ledata(offset: u16, data: &[u8]) -> Vec<u8> {
    let mut body = vec![1];
    body.extend_from_slice(&offset.to_le_bytes());
    body.extend_from_slice(data);
    record(0xa0, &body)
}

/// A module: header, names, one `_TEXT` segment, `GAMMA`, then `more`.
fn module(more: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = [THEADR_HELLO, LNAMES, SEGDEF_TEXT, PUBDEF_GAMMA].concat();
    for part in more {
        bytes.extend_from_slice(part);
    }
    bytes
}

/// DECODE-5
#[test]
fn decode_5_the_builder_reproduces_the_specifications_checksums() {
    let theadr = record(0x80, &[7, b'h', b'e', b'l', b'l', b'o', b'.', b'c']);

    assert_eq!(theadr, THEADR_HELLO);
}

/// DECODE-5
#[test]
fn decode_5_a_code_segment_and_its_public_name_are_read() {
    let bytes = module(&[ledata(0, &[0x90, 0x90, 0xc3])]);

    let module = parse(&bytes).expect("module");

    assert_eq!(module.segments.len(), 1);
    assert_eq!(
        (
            module.segments[0].name.as_str(),
            module.segments[0].class.as_str()
        ),
        ("_TEXT", "CODE")
    );
    assert!(module.segments[0].is_code());
    assert_eq!(module.segments[0].data, [0x90, 0x90, 0xc3]);
    assert_eq!(
        module.publics,
        [Public {
            name: "GAMMA".to_owned(),
            segment: 0,
            offset: 2
        }]
    );
}

/// DECODE-5
#[test]
fn decode_5_iterated_data_expands_its_nested_blocks() {
    let bytes = module(&[LIDATA_ALPHA_BETA.to_vec()]);

    let module = parse(&bytes).expect("module");

    assert_eq!(module.segments[0].data, b"ALPHABETA".repeat(10));
}

/// DECODE-5
#[test]
fn decode_5_data_records_fill_a_segment_at_their_offsets() {
    let bytes = module(&[ledata(4, &[0xaa]), ledata(0, &[0xbb, 0xcc])]);

    let module = parse(&bytes).expect("module");

    assert_eq!(module.segments[0].data, [0xbb, 0xcc, 0, 0, 0xaa]);
}

/// DECODE-5
#[test]
fn decode_5_only_an_omf_header_makes_an_omf_object() {
    assert!(is_omf(THEADR_HELLO));
    // A COFF i386 header, an ELF header, and a THEADR whose length disagrees with its name.
    assert!(!is_omf(&[0x4c, 0x01, 0x03, 0x00]));
    assert!(!is_omf(b"\x7fELF\x01\x01\x01\x00"));
    assert!(!is_omf(&[0x80, 0x20, 0x00, 0x07, b'h', b'i']));
    assert!(!is_omf(&[]));
}

/// DECODE-6
#[test]
fn decode_6_a_fixup_is_a_relocation_as_wide_as_its_location() {
    // call _g: e8 00 00; self-relative 16-bit offset at 1, frame by target, external 1.
    let fixupp = record(0x9c, &[0x84, 0x01, 0x56, 0x01]);
    let bytes = module(&[extdef(&["_g"]), ledata(0, &[0xe8, 0, 0, 0xc3]), fixupp]);

    let module = parse(&bytes).expect("module");

    assert_eq!(
        module.segments[0].fixups,
        [Fixup {
            offset: 1,
            width: 2,
            target: "_g".to_owned()
        }]
    );
}

/// DECODE-6
#[test]
fn decode_6_a_fixup_through_a_target_thread_names_the_threads_target() {
    // THREAD: target thread 0, method 2 (external), index 1; then a fixup that names it
    // (F=1 frame thread 0, T=1, P=1, thread 0) with a 16-bit segment-relative offset at 1.
    let fixupp = record(0x9c, &[0x08, 0x01, 0xc4, 0x01, 0x8c]);
    let bytes = module(&[extdef(&["_g"]), ledata(0, &[0xb8, 0, 0, 0xc3]), fixupp]);

    let module = parse(&bytes).expect("module");

    assert_eq!(
        module.segments[0].fixups,
        [Fixup {
            offset: 1,
            width: 2,
            target: "_g".to_owned()
        }]
    );
}

/// DECODE-6
#[test]
fn decode_6_a_target_displacement_is_read_past() {
    // Frame datum (F0, segment 1), explicit target T0 segment 1 with a 2-byte displacement,
    // then a second fixup that must start where the first one ends.
    let fixupp = record(
        0x9c,
        &[
            0xc4, 0x01, 0x00, 0x01, 0x01, 0x07, 0x00, 0xc4, 0x03, 0x44, 0x01,
        ],
    );
    let bytes = module(&[ledata(0, &[0; 8]), fixupp]);

    let module = parse(&bytes).expect("module");

    let offsets: Vec<usize> = module.segments[0].fixups.iter().map(|f| f.offset).collect();
    assert_eq!(offsets, [1, 3]);
}

/// DECODE-6
#[test]
fn decode_6_a_location_type_sets_the_width() {
    for (location, width) in [(0u8, 1), (1, 2), (2, 2), (3, 4), (4, 1), (9, 4), (11, 6)] {
        // Segment-relative, location type `location`, offset 0; frame F4 (no datum),
        // target segment 1 by index, no displacement.
        let locat = 0xc0 | (location << 2);
        let fixupp = record(0x9c, &[locat, 0x00, 0x44, 0x01]);
        let bytes = module(&[ledata(0, &[0; 8]), fixupp]);

        let module = parse(&bytes).expect("module");

        assert_eq!(
            module.segments[0].fixups,
            [Fixup {
                offset: 0,
                width,
                target: "_TEXT".to_owned()
            }],
            "location {location}"
        );
    }
}

/// DECODE-7
#[test]
fn decode_7_a_malformed_object_is_an_error_not_a_panic() {
    let fixupp = record(0x9c, &[0x84, 0x01, 0x56, 0x01]);
    let whole = module(&[
        extdef(&["_g"]),
        ledata(0, &[0xe8, 0, 0, 0xc3]),
        fixupp.clone(),
    ]);
    let before_data = module(&[extdef(&["_g"]), fixupp.clone()]);
    let no_extern = module(&[ledata(0, &[0xe8, 0, 0, 0xc3]), fixupp]);
    let no_segment = [THEADR_HELLO, LNAMES, PUBDEF_GAMMA].concat();
    let far_offset = module(&[record(0xa1, &[1, 0xff, 0xff, 0xff, 0x7f, 0xaa])]);
    let nested: Vec<u8> = {
        // Seventeen levels of block count 1, each repeated once.
        let mut body = vec![1, 0, 0];
        for _ in 0..17 {
            body.extend_from_slice(&[1, 0, 1, 0]);
        }
        body.extend_from_slice(&[1, 0, 0, 0, 0]);
        record(0xa2, &body)
    };
    let cases = [
        ("cut inside a record", whole[..whole.len() - 3].to_vec()),
        ("a fixup before any data", before_data),
        ("an external past its list", no_extern),
        ("a public name in no segment", no_segment),
        (
            "a record longer than the file",
            vec![0x80, 0xff, 0x00, 0x01],
        ),
        ("data far past the supported size", far_offset),
        ("blocks nested too deep", module(&[nested])),
    ];
    for (what, bytes) in cases {
        assert!(parse(&bytes).is_err(), "{what} parsed");
    }
}
