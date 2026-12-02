use object::write::{Object, Relocation, Symbol, SymbolSection};
use object::{
    Architecture, BinaryFormat, Endianness, RelocationFlags, SectionKind, SymbolFlags, SymbolKind,
    SymbolScope,
};
use serde_json::json;

use super::Handle;
use crate::script::{Limits, Script};

/// `IMAGE_REL_I386_DIR32` and `IMAGE_REL_I386_REL32`.
const DIR32: u16 = 0x06;
const REL32: u16 = 0x14;

fn load(source: &str) -> Script {
    Script::load(source.as_bytes(), "test.lua", Limits::default()).expect("the script loads")
}

/// A one-function object: `code` in `.text`, as symbol `name` of its whole size,
/// with relocations `(offset, target, type)` against undefined symbols.
fn object(
    format: BinaryFormat,
    architecture: Architecture,
    endianness: Endianness,
    name: &str,
    code: &[u8],
    relocations: &[(u64, &str, u16)],
) -> Vec<u8> {
    let mut object = Object::new(format, architecture, endianness);
    // The names already carry any `_` an i386 compiler adds.
    object.mangling = object::write::Mangling::None;
    let text = object.add_section(Vec::new(), b".text".to_vec(), SectionKind::Text);
    object.append_section_data(text, code, 4);
    object.add_symbol(Symbol {
        name: name.as_bytes().to_vec(),
        value: 0,
        size: code.len() as u64,
        kind: SymbolKind::Text,
        scope: SymbolScope::Linkage,
        weak: false,
        section: SymbolSection::Section(text),
        flags: SymbolFlags::None,
    });
    for &(offset, target, typ) in relocations {
        let symbol = object.add_symbol(Symbol {
            name: target.as_bytes().to_vec(),
            value: 0,
            size: 0,
            kind: SymbolKind::Unknown,
            scope: SymbolScope::Unknown,
            weak: false,
            section: SymbolSection::Undefined,
            flags: SymbolFlags::None,
        });
        object
            .add_relocation(
                text,
                Relocation {
                    offset,
                    symbol,
                    addend: 0,
                    flags: RelocationFlags::Coff {
                        typ: object::pe::RelocationType(typ),
                    },
                },
            )
            .expect("the relocation is added");
    }
    object.write().expect("the object is written")
}

fn coff(name: &str, code: &[u8], relocations: &[(u64, &str, u16)]) -> Handle {
    Handle::new(object(
        BinaryFormat::Coff,
        Architecture::I386,
        Endianness::Little,
        name,
        code,
        relocations,
    ))
}

/// `addiu sp, sp, -8; jr ra; nop`, big-endian.
fn mips() -> Handle {
    Handle::new(object(
        BinaryFormat::Elf,
        Architecture::Mips,
        Endianness::Big,
        "f",
        &[0x27, 0xbd, 0xff, 0xf8, 0x03, 0xe0, 0x00, 0x08, 0, 0, 0, 0],
        &[],
    ))
}

/// `call _g; mov eax, [_data]; ret`.
fn calling() -> Handle {
    coff(
        "_f",
        &[0xe8, 0, 0, 0, 0, 0xa1, 0, 0, 0, 0, 0xc3],
        &[(1, "_g", REL32), (6, "_data", DIR32)],
    )
}

#[test]
fn addon_4_a_mips_function_decodes_to_its_ops() {
    let script = load(
        "function probe(h)
           local code = h:bytes('f')
           local ins = rbit.decode(h, code)
           local out = { count = #ins, nop = ins[3].op == rbit.decode('mips', string.rep('\\0', 4))[1].op }
           out.addiu = { offset = ins[1].offset, text = ins[1].text, len = #ins[1].bytes }
           out.jr = { offset = ins[2].offset, text = ins[2].text, distinct = ins[1].op ~= ins[2].op }
           out.registers = #ins[1].registers
           out.x86_extras = ins[1].mnemonic
           return out
         end",
    );

    let value = script.call("probe", mips()).expect("probe runs");

    assert_eq!(value["count"], json!(3));
    assert_eq!(value["nop"], json!(true), "equal words share an op key");
    assert_eq!(value["addiu"]["offset"], json!(0));
    assert_eq!(value["addiu"]["len"], json!(4));
    assert!(value["addiu"]["text"].as_str().unwrap().contains("addiu"));
    assert_eq!(value["jr"]["offset"], json!(4));
    assert!(value["jr"]["text"].as_str().unwrap().contains("jr"));
    assert_eq!(value["jr"]["distinct"], json!(true));
    assert_eq!(value["registers"], json!(2), "addiu names sp twice");
    assert_eq!(value["x86_extras"], json!(null), "MIPS has no x86 facts");
}

#[test]
fn addon_4_an_x86_function_lists_its_relocations() {
    let script = load(
        "function probe(h)
           local rows = h:relocations('_f')
           local missing, why = h:relocations('_nope')
           return { rows = rows, missing = missing, why = why ~= nil }
         end",
    );

    let value = script.call("probe", calling()).expect("probe runs");

    let rows = value["rows"].as_array().expect("a list");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (&rows[0]["offset"], &rows[0]["target"]),
        (&json!(1), &json!("_g"))
    );
    assert_eq!(rows[0]["raw"], json!(REL32));
    assert_eq!(rows[0]["kind"], json!("relative"));
    assert_eq!(
        (&rows[1]["offset"], &rows[1]["target"]),
        (&json!(6), &json!("_data"))
    );
    assert_eq!(rows[1]["raw"], json!(DIR32));
    assert_eq!(value["missing"], json!(null));
    assert_eq!(value["why"], json!(true));
}

#[test]
fn addon_4_symbols_sections_and_function_bytes_are_listed() {
    let script = load(
        "function probe(h)
           local found
           for _, symbol in ipairs(h:symbols()) do
             if symbol.name == '_f' then found = symbol end
           end
           local text
           for _, section in ipairs(h:sections()) do
             if section.name == '.text' then text = section end
           end
           return { symbol = found, section = text, bytes = { h:bytes('_f'):byte(1, -1) } }
         end",
    );

    let value = script.call("probe", calling()).expect("probe runs");

    assert_eq!(value["symbol"]["address"], json!(0));
    assert_eq!(value["symbol"]["kind"], json!("text"));
    assert_eq!(value["section"]["size"], json!(11));
    assert_eq!(value["section"]["kind"], json!("text"));
    assert_eq!(value["bytes"][0], json!(0xe8));
    assert_eq!(value["bytes"][10], json!(0xc3));
}

#[test]
fn addon_5_an_x86_instruction_carries_what_a_proposer_needs() {
    let script = load(
        "function probe(h)
           local code, why = h:bytes('_f')
           local out = {}
           for i, ins in ipairs(rbit.decode(h, code or error(why))) do
             out[i] = { mnemonic = ins.mnemonic, flow = ins.flow, regs = ins.regs,
                        displacement = ins.displacement, form = ins.form }
           end
           return out
         end",
    );

    let value = script.call("probe", calling()).expect("probe runs");

    let call = &value[0];
    assert_eq!(call["mnemonic"], json!("Call"));
    assert_eq!(call["flow"], json!("call"));
    let load = &value[1];
    assert_eq!(load["mnemonic"], json!("Mov"));
    assert_eq!(load["regs"], json!(["eax"]));
    assert_eq!(load["displacement"], json!(0));
    assert!(
        load["form"]
            .as_str()
            .unwrap()
            .starts_with("Mov_EAX_moffs32")
    );
    assert_eq!(value[2]["flow"], json!("return"));
}

#[test]
fn addon_5_each_instruction_set_decodes_by_name() {
    let script = load(
        "function probe()
           local out = {}
           for _, isa in ipairs({ 'x86', 'x86_64', 'mips', 'mipsel', 'r3000', 'r5900', 'allegrex',
                                  'rsp', 'ppc', 'xenon', 'altivec', 'arm', 'thumb', 'aarch64',
                                  'sh', 'sh_be' }) do
             out[isa] = #rbit.decode(isa, string.rep('\\0', 8))
           end
           return out
         end",
    );

    let value = script.call("probe", ()).expect("probe runs");

    let counts = value.as_object().expect("a table");
    assert_eq!(counts.len(), 16);
    // 8 zero bytes: 4-byte words, 2-byte Thumb and SH halfwords, x86 as it decodes.
    assert_eq!(counts["mips"], json!(2));
    assert_eq!(counts["ppc"], json!(2));
    assert_eq!(counts["aarch64"], json!(2));
    assert_eq!(counts["thumb"], json!(4));
    assert_eq!(counts["sh"], json!(4));
}

#[test]
fn addon_5_an_unknown_instruction_set_is_an_error() {
    let script = load("function probe() return rbit.decode('z80', 'x') end");

    let halt = script.call("probe", ()).expect_err("fails");

    assert!(halt.to_string().contains("z80"), "{halt}");
}

#[test]
fn addon_6_no_path_or_io_reaches_a_file() {
    let script = load(
        "function probe(h)
           local names = {}
           for name in pairs(rbit) do names[#names + 1] = name end
           table.sort(names)
           local opened = pcall(function() return io.open('/etc/passwd') end)
           local required = pcall(function() return require('os') end)
           local from_path = pcall(function() return rbit.decode('/etc/passwd', 'x') end)
           local rewritten = pcall(function() return rbit.rewrite('/tmp/x.obj', {}) end)
           local listed = pcall(function() return h:open('/etc/passwd') end)
           return { names = names, opened = opened, required = required, from_path = from_path,
                    rewritten = rewritten, listed = listed, io = io == nil, os = os == nil }
         end",
    );

    let value = script.call("probe", mips()).expect("probe runs");

    assert_eq!(value["names"], json!(["decode", "rewrite"]));
    for name in ["opened", "required", "from_path", "rewritten", "listed"] {
        assert_eq!(value[name], json!(false), "{name} succeeded");
    }
    assert_eq!(value["io"], json!(true));
    assert_eq!(value["os"], json!(true));
}

#[test]
fn addon_7_rewrite_returns_a_new_handle_and_leaves_the_old_one() {
    // mov eax, 1; mov ecx, 2; ret: the two moves are independent.
    let handle = coff("_f", &[0xb8, 1, 0, 0, 0, 0xb9, 2, 0, 0, 0, 0xc3], &[]);
    let script = load(
        "function probe(h)
           local new, why = rbit.rewrite(h, { 'schedule', '--symbol', '_f', '--order', '1,0,2' })
           return { why = why, before = { h:bytes('_f'):byte(1, 2) },
                    after = { new:bytes('_f'):byte(1, 2) } }
         end",
    );

    let value = script.call("probe", handle).expect("probe runs");

    assert_eq!(value["why"], json!(null));
    assert_eq!(value["before"], json!([0xb8, 1]));
    assert_eq!(value["after"], json!([0xb9, 2]));
}

#[test]
fn addon_7_rewrite_refuses_with_the_checkers_reason() {
    // mov eax, 1; add eax, 2; ret: the add reads the move's result.
    let handle = coff("_f", &[0xb8, 1, 0, 0, 0, 0x83, 0xc0, 2, 0xc3], &[]);
    let script = load(
        "function probe(h)
           local new, why = rbit.rewrite(h, { 'schedule', '--symbol', '_f', '--order', '1,0,2' })
           return { new = new, why = why, bytes = { h:bytes('_f'):byte(1, 1) } }
         end",
    );

    let value = script.call("probe", handle).expect("probe runs");

    assert_eq!(value["new"], json!(null));
    assert!(
        value["why"].as_str().is_some_and(|why| !why.is_empty()),
        "{value}"
    );
    assert_eq!(value["bytes"], json!([0xb8]));
}
