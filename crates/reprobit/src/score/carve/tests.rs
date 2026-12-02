use super::*;

fn place(address: u64, size: Option<u64>) -> Place {
    Place { address, size }
}

#[test]
fn splat_lines_read_address_and_size_and_skip_other_attributes() {
    let map = parse("// c\n\nfoo = 0x80010000; // type:func size:0x40 rom:0x1000\nbar = 0x10; // size:16\nbaz = 0x20;\n").expect("map");

    assert_eq!(map["foo"], place(0x8001_0000, Some(0x40)));
    assert_eq!(map["bar"], place(0x10, Some(16)));
    assert_eq!(map["baz"], place(0x20, None));
}

#[test]
fn plain_lines_are_hex_with_or_without_a_prefix() {
    let map = parse("# c\n00100000 40 foo\n0x100040 0x8 bar\n").expect("map");

    assert_eq!(map["foo"], place(0x0010_0000, Some(0x40)));
    assert_eq!(map["bar"], place(0x0010_0040, Some(8)));
}

#[test]
fn a_malformed_line_names_its_number() {
    for text in ["foo bar\n", "a b c d\n", "x = zz;\n", "1000 zz foo\n"] {
        let error = format!("{:#}", parse(text).expect_err(text));
        assert!(error.contains("line 1"), "{text:?}: {error}");
    }
}
