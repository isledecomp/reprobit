use super::{cpio, deb, pkg};

#[test]
fn deb_needs_an_ar_archive() {
    let error = deb::data_tar(b"not an archive").expect_err("not ar");
    assert_eq!(error.to_string(), "not an ar archive");
}

#[test]
fn deb_member_past_the_end_fails() {
    let mut bytes = b"!<arch>\n".to_vec();
    bytes.extend(
        format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            "data.tar", 0, 0, 0, "100644", 99
        )
        .as_bytes(),
    );
    let error = deb::data_tar(&bytes).expect_err("truncated");
    assert!(error.to_string().contains("past the end"), "{error}");
}

#[test]
fn cpio_reads_newc() {
    let mut bytes = Vec::new();
    for (name, mode, data) in [
        ("a", 0o100_644_u32, &b"xyz"[..]),
        ("TRAILER!!!", 0, &b""[..]),
    ] {
        let fields = [
            1,
            mode as usize,
            0,
            0,
            1,
            0,
            data.len(),
            0,
            0,
            0,
            0,
            name.len() + 1,
            0,
        ];
        bytes.extend(b"070701");
        for value in fields {
            bytes.extend(format!("{value:08x}").as_bytes());
        }
        bytes.extend(name.as_bytes());
        bytes.push(0);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(data);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
    }
    let entries = cpio::entries(&bytes).expect("newc");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].path, entries[0].data, entries[0].kind()),
        ("a", &b"xyz"[..], cpio::Kind::File)
    );
}

#[test]
fn cpio_rejects_an_unknown_header() {
    let error = cpio::entries(b"garbage").expect_err("no magic");
    assert!(error.to_string().contains("no cpio header"), "{error}");
}

#[test]
fn pkg_needs_a_xar_archive() {
    let error = pkg::payloads(&[0; 40]).expect_err("not xar");
    assert_eq!(error.to_string(), "not a xar archive");
}
