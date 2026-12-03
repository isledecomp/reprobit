use object::{Architecture, BinaryFormat, Endianness};
use serde_json::json;

use super::Handle;
use crate::script::fixtures::{self, DIR32, REL32};
use crate::script::{Limits, Script};

fn load(source: &str) -> Script {
    Script::load(source.as_bytes(), "test.lua", Limits::default()).expect("the script loads")
}

fn coff(name: &str, code: &[u8], relocations: &[(u64, &str, u16)]) -> Handle {
    Handle::new(fixtures::coff(name, code, relocations))
}

/// `addiu sp, sp, -8; jr ra; nop`, big-endian.
fn mips() -> Handle {
    Handle::new(fixtures::object(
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
/// ADDON-4.
fn addon_4_mips_function_decodes_to_ops() {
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
/// ADDON-5.
fn addon_5_immediate_is_first_immediate_operand() {
    let script = load(
        "function probe(h)
           local ins = rbit.decode(h, h:bytes('f'))
           return { addiu = ins[1].immediate, jr = ins[2].immediate == nil }
         end",
    );

    let value = script.call("probe", mips()).expect("probe runs");

    assert_eq!(value["addiu"], json!(-8));
    assert_eq!(value["jr"], json!(true));
}

#[test]
/// ADDON-4.
fn addon_4_x86_function_lists_relocations() {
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

/// `R_X86_64_PLT32` and `R_MIPS_26`.
const X86_64_PLT32: u32 = 4;
const MIPS_26: u32 = 4;

#[test]
/// ADDON-17.
fn addon_17_rela_relocation_carries_explicit_addend() {
    let object = fixtures::elf_relocated(
        Architecture::X86_64,
        Endianness::Little,
        "f",
        &[0xe8, 0, 0, 0, 0, 0xc3],
        (1, "g", X86_64_PLT32, 12),
    );
    let script = load("function probe(h) return h:relocations('f') end");

    let rows = script
        .call("probe", Handle::new(object))
        .expect("probe runs");

    assert_eq!(rows[0]["target"], json!("g"));
    assert_eq!(rows[0]["addend"], json!(12));
}

#[test]
/// ADDON-17.
fn addon_17_rel_relocation_has_no_addend() {
    let object = fixtures::elf_relocated(
        Architecture::Mips,
        Endianness::Big,
        "f",
        &[0x0c, 0, 0, 0, 0x03, 0xe0, 0x00, 0x08, 0, 0, 0, 0],
        (0, "g", MIPS_26, 0),
    );
    let script = load(
        "function probe(h) local r = h:relocations('f')[1] return { none = r.addend == nil, target = r.target } end",
    );

    let value = script
        .call("probe", Handle::new(object))
        .expect("probe runs");

    assert_eq!(value, json!({"none": true, "target": "g"}));
}

#[test]
/// ADDON-4.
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
/// ADDON-5.
fn addon_5_x86_instruction_carries_what_proposer_needs() {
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
/// ADDON-5.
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
/// ADDON-5.
fn addon_5_unknown_instruction_set_is_error() {
    let script = load("function probe() return rbit.decode('z80', 'x') end");

    let halt = script.call("probe", ()).expect_err("fails");

    assert!(halt.to_string().contains("z80"), "{halt}");
}

#[test]
/// ADDON-6.
fn addon_6_no_path_or_io_reaches_file() {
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

    assert_eq!(
        value["names"],
        json!(["decode", "encode", "patch", "rewrite"])
    );
    for name in ["opened", "required", "from_path", "rewritten", "listed"] {
        assert_eq!(value[name], json!(false), "{name} succeeded");
    }
    assert_eq!(value["io"], json!(true));
    assert_eq!(value["os"], json!(true));
}

#[test]
/// ADDON-7.
fn addon_7_rewrite_returns_new_handle_and_leaves_old_one() {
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
/// ADDON-7.
fn addon_7_rewrite_refuses_with_checkers_reason() {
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

#[test]
/// ADDON-10.
fn addon_10_rbit_has_no_propose() {
    let script = load(
        "function probe()
           return { propose = type(rbit.propose), rewrite = type(rbit.rewrite) }
         end",
    );

    let value = script.call("probe", ()).expect("probe runs");

    assert_eq!(value, json!({ "propose": "nil", "rewrite": "function" }));
}

#[test]
/// ADDON-13.
fn addon_13_patch_writes_copy() {
    let script = load(
        "function probe(h)
           local patched = rbit.patch(h, '_f', 1, '\\2\\0\\0\\0')
           return { new = { patched:bytes('_f'):byte(1, -1) }, old = { h:bytes('_f'):byte(1, -1) } }
         end",
    );

    let value = script
        .call("probe", coff("_f", &[0xb8, 1, 0, 0, 0, 0xc3], &[]))
        .expect("probe runs");

    assert_eq!(value["new"], json!([0xb8, 2, 0, 0, 0, 0xc3]));
    assert_eq!(value["old"], json!([0xb8, 1, 0, 0, 0, 0xc3]));
}

#[test]
/// ADDON-13.
fn addon_13_patch_refuses_relocated_field_and_past_end() {
    let script = load(
        "function probe(h)
           local over, why_over = rbit.patch(h, '_f', 2, '\\0')
           local past, why_past = rbit.patch(h, '_f', 10, '\\0\\0')
           return { over = over == nil, why_over = why_over, past = past == nil, why_past = why_past }
         end",
    );

    let value = script.call("probe", calling()).expect("probe runs");

    assert_eq!(value["over"], json!(true));
    assert!(
        value["why_over"].as_str().unwrap().contains("relocation"),
        "{value}"
    );
    assert_eq!(value["past"], json!(true));
    assert!(
        value["why_past"].as_str().unwrap().contains("end"),
        "{value}"
    );
}

/// Per set: a base instruction and the same with other registers and immediate, in memory
/// order, as each set's assembler wrote them: llvm-mc 23.1.6 `-show-encoding` for x86
/// (`add eax, 1` / `add ecx, 2`), PowerPC (`addi 3,3,1` / `addi 4,5,-8`; `vaddubm 2,3,4` /
/// `vaddubm 5,3,4` with `-mattr=+altivec`), ARM (`add r0, r1, #1` / `add r2, r1, #4`), Thumb
/// (`adds r0, r1, #1` / `adds r2, r1, #3`) and `AArch64` (`add x0, x1, #1` / `add x2, x1, #8`);
/// GNU as 2.47 read back by objdump for MIPS (`addiu v0,a0,1` / `addiu v1,a0,2`, with
/// `-EB`, `-EL -march=r3000`), R5900 (`paddw v0,a0,a1` / `paddw v1,a0,a2`) and Allegrex
/// (`max v0,a0,a1` / `max v1,a0,a2`); GNU as 2.45 for `sh-elf` (`add #1,r4` / `add #-8,r5`,
/// little- and big-endian); armips at 62adab4 `.rsp` for the N64 RSP (`vadd $v2,$v3,$v4` /
/// `vadd $v5,$v6,$v4`), which GNU as has no target for.
const ENCODINGS: [(&str, &str, &str); 16] = [
    ("x86", "83c001", "83c102"),
    ("x86_64", "83c001", "83c102"),
    ("mips", "24820001", "24830002"),
    ("mipsel", "01008224", "02008324"),
    ("r3000", "01008224", "02008324"),
    ("r5900", "08108570", "08188670"),
    ("allegrex", "2c108500", "2c188600"),
    ("rsp", "4a041890", "4a043150"),
    ("ppc", "38630001", "3885fff8"),
    ("xenon", "10432000", "10a32000"),
    ("altivec", "10432000", "10a32000"),
    ("arm", "010081e2", "042081e2"),
    ("thumb", "481c", "ca1c"),
    ("aarch64", "20040091", "22200091"),
    ("sh", "0174", "f875"),
    ("sh_be", "7401", "75f8"),
];

#[test]
/// ADDON-14.
fn addon_14_encode_matches_each_sets_assembler() {
    let script = load(
        "local function bytes(hex)
           return (hex:gsub('..', function(pair) return string.char(tonumber(pair, 16)) end))
         end
         function probe(isa, base, other)
           local ins = rbit.decode(isa, bytes(base))[1]
           local want = rbit.decode(isa, bytes(other))[1]
           ins.registers = want.registers
           ins.immediate = want.immediate
           local out, why = rbit.encode(isa, ins)
           if not out then return why end
           return (out:gsub('.', function(c) return string.format('%02x', c:byte()) end))
         end",
    );

    for (isa, base, other) in ENCODINGS {
        let value = script
            .call("probe", (isa, base, other))
            .expect("probe runs");
        assert_eq!(value, json!(other), "{isa}");
    }
}

#[test]
/// ADDON-14.
fn addon_14_encode_refuses_immediate_form_cannot_hold() {
    let script = load(
        "function probe()
           local ins = rbit.decode('x86', '\\131\\192\\1')[1]
           ins.immediate = 1000
           local out, why = rbit.encode('x86', ins)
           return { out = out == nil, why = why }
         end",
    );

    let value = script.call("probe", ()).expect("probe runs");

    assert_eq!(value["out"], json!(true));
    assert!(value["why"].is_string(), "{value}");
}

/// ADDON-24: a data symbol gives its own bytes, its size and the relocations inside it.
#[test]
fn addon_24_data_symbol_gives_bytes_and_relocations() {
    let object = fixtures::elf_with_data("f", &[0; 8], "$12", &[1, 2, 3, 4, 0, 0, 0, 0], (4, "g"));
    let script = load(
        "function probe(h)
           local data = h:data('$12')
           return { bytes = { data.bytes:byte(1, -1) }, size = data.size, relocations = data.relocations }
         end",
    );

    let value = script
        .call("probe", Handle::new(object))
        .expect("probe runs");

    assert_eq!(value["size"], json!(8));
    assert_eq!(value["bytes"], json!([1, 2, 3, 4, 0, 0, 0, 0]));
    let rows = value["relocations"].as_array().expect("a list");
    assert_eq!(rows.len(), 1, "{value}");
    assert_eq!(
        (&rows[0]["offset"], &rows[0]["target"], &rows[0]["raw"]),
        (&json!(4), &json!("g"), &json!(fixtures::MIPS_32))
    );
}

/// ADDON-24: a function and a missing symbol give `nil` and a reason.
#[test]
fn addon_24_non_data_symbol_gives_reason() {
    let object = fixtures::elf_with_data("f", &[0; 8], "$12", &[0; 8], (0, "g"));
    let script = load(
        "function probe(h)
           local out = {}
           for _, name in ipairs({'f', 'missing'}) do
             local data, why = h:data(name)
             out[name] = { data = data, why = why ~= nil }
           end
           return out
         end",
    );

    let value = script
        .call("probe", Handle::new(object))
        .expect("probe runs");

    assert_eq!(value["f"], json!({"why": true}), "{value}");
    assert_eq!(value["missing"], json!({"why": true}), "{value}");
}
