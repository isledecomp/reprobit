//! SCAN-8 and SCAN-9: `rbit scan` lists the symbols a file defines and the compilers it names.

use object::{Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind};
use object::{SymbolScope, write};
use serde_json::{Value, json};

use super::scan::{put, scan};

/// An ELF defining `main` and `helper` in `.text` and `table` in `.data`.
fn elf_with_symbols() -> Vec<u8> {
    let mut file = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    let text = file.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    let data = file.add_section(Vec::new(), b".data".to_vec(), SectionKind::Data);
    for (name, section, bytes, kind) in [
        ("main", text, &[0_u8; 8][..], SymbolKind::Text),
        ("helper", text, &[0; 12][..], SymbolKind::Text),
        ("table", data, &[0; 4][..], SymbolKind::Data),
    ] {
        let symbol = file.add_symbol(write::Symbol {
            name: name.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind,
            scope: SymbolScope::Linkage,
            weak: false,
            section: write::SymbolSection::Undefined,
            flags: SymbolFlags::None,
        });
        file.add_symbol_data(symbol, section, bytes, 4);
    }
    file.write().expect("elf")
}

/// `(name, address, size, kind)` of each listed symbol.
fn symbols(found: &Value) -> Vec<(String, u64, u64, String)> {
    found["symbols"]
        .as_array()
        .expect("symbols")
        .iter()
        .map(|symbol| {
            (
                symbol["name"].as_str().expect("name").to_owned(),
                symbol["address"].as_u64().expect("address"),
                symbol["size"].as_u64().expect("size"),
                symbol["kind"].as_str().expect("kind").to_owned(),
            )
        })
        .collect()
}

/// SCAN-8: defined symbols by address, with size and kind, capped by `--limit`.
#[test]
fn scan_8_defined_symbols_are_listed_by_address() {
    let elf = elf_with_symbols();

    let found = scan(&elf, &[]);

    let listed = symbols(&found);
    let functions: Vec<_> = listed.iter().filter(|item| item.3 == "function").collect();
    assert_eq!(
        functions
            .iter()
            .map(|item| (item.0.as_str(), item.1, item.2))
            .collect::<Vec<_>>(),
        [("main", 0, 8), ("helper", 8, 12)]
    );
    assert!(
        listed
            .iter()
            .any(|item| item == &("table".to_owned(), 0, 4, "data".to_owned()))
    );
    assert_eq!(found["symbols_total"], 3);

    let capped = scan(&elf, &["--limit", "1"]);
    assert_eq!(symbols(&capped).len(), 1);
    assert_eq!(capped["symbols_total"], 3);
}

/// `(name, version, source)` of each listed compiler.
fn compilers(found: &Value) -> Vec<(String, Value, String)> {
    found["compilers"]
        .as_array()
        .expect("compilers")
        .iter()
        .map(|item| {
            (
                item["name"].as_str().expect("name").to_owned(),
                item.get("version").cloned().unwrap_or(Value::Null),
                item["source"].as_str().expect("source").to_owned(),
            )
        })
        .collect()
}

/// SCAN-9: `.comment` lines and DWARF producers name their compiler and version.
#[test]
fn scan_9_comment_and_dwarf_producer_name_the_compiler() {
    let mut file = write::Object::new(BinaryFormat::Elf, Architecture::Mips, Endianness::Little);
    let comment = file.add_section(Vec::new(), b".comment".to_vec(), SectionKind::OtherString);
    file.append_section_data(comment, b"\0GCC: (GNU) 2.95.2\0", 1);
    // One abbreviation: a compile unit, no children, with a `DW_AT_producer` string.
    let abbrev = file.add_section(Vec::new(), b".debug_abbrev".to_vec(), SectionKind::Debug);
    file.append_section_data(abbrev, &[1, 0x11, 0, 0x25, 0x08, 0, 0, 0], 1);
    let info = file.add_section(Vec::new(), b".debug_info".to_vec(), SectionKind::Debug);
    let producer = b"GNU C 3.2 -O2\0";
    let length = u32::try_from(2 + 4 + 1 + 1 + producer.len()).expect("length");
    let mut unit = length.to_le_bytes().to_vec();
    unit.extend([4, 0, 0, 0, 0, 0, 4, 1]);
    unit.extend(producer);
    file.append_section_data(info, &unit, 1);

    let found = scan(&file.write().expect("elf"), &[]);

    let listed = compilers(&found);
    assert!(
        listed.contains(&("gcc".to_owned(), json!("2.95.2"), "comment".to_owned())),
        "{listed:?}"
    );
    assert!(
        listed.contains(&("gcc".to_owned(), json!("3.2"), "dwarf".to_owned())),
        "{listed:?}"
    );
}

/// SCAN-9: each Rich header entry gives an MSVC build.
#[test]
fn scan_9_a_rich_header_gives_the_msvc_build() {
    let mut file = vec![0; 0x200];
    put(&mut file, 0, b"MZ");
    put(&mut file, 0x3c, &0x100_u32.to_le_bytes());
    let key = 0x1234_5678_u32;
    let words = [
        u32::from_le_bytes(*b"DanS") ^ key,
        key,
        key,
        key,
        0x005d_1fe8 ^ key, // product 93 (0x5d), build 8168 (0x1fe8)
        0x3 ^ key,
        u32::from_le_bytes(*b"Rich"),
        key,
    ];
    for (index, word) in words.iter().enumerate() {
        put(&mut file, 0x80 + index * 4, &word.to_le_bytes());
    }

    let found = scan(&file, &[]);

    assert_eq!(
        compilers(&found),
        [("msvc".to_owned(), json!("8168"), "rich".to_owned())]
    );
}

/// SCAN-9: a string that names a compiler is one, and a file naming none has none.
#[test]
fn scan_9_a_compiler_string_is_found_and_plain_bytes_name_none() {
    let text = "Metrowerks CodeWarrior C/C++ x86 V2.4";
    let mut file = vec![0; 0x80];
    put(&mut file, 0x10, text.as_bytes());

    let found = scan(&file, &["--limit", "0"]);

    assert_eq!(found["compilers"][0]["name"], "mwcc");
    assert_eq!(found["compilers"][0]["source"], "string");
    assert_eq!(found["compilers"][0]["text"], text);
    assert_eq!(scan(&[0x11; 300], &[])["compilers"], json!([]));
}
