//! Reading a linker symbol's class, method, parameters and flags. The `CodeWarrior` symbols
//! are real ones from the Maximo: Army of Zin PS2 decompilation.

use serde_json::{Value, json};

use super::{World, succeeds};

/// The one entry `rbit --json demangle <symbol>` prints.
fn demangle(symbol: &str) -> Value {
    let world = World::new();
    let run = world.rbit(&["demangle", symbol]);
    let list = succeeds(&run).as_array().expect("an array");
    assert_eq!(list.len(), 1, "{list:?}");
    list[0].clone()
}

/// DEMANGLE-1
#[test]
fn demangle_1_a_const_method_names_its_nested_class() {
    let entry = demangle("what__Q23std9exceptionCFv");
    assert_eq!(entry["scheme"], "codewarrior");
    assert_eq!(entry["demangled"], "std::exception::what(void) const");
    assert_eq!(entry["class"], "std::exception");
    assert_eq!(entry["method"], "what");
    assert_eq!(entry["params"], json!([]));
    assert_eq!(entry["const"], true);
}

/// DEMANGLE-1
#[test]
fn demangle_1_a_method_without_the_const_marker_is_not_const() {
    let entry = demangle("Execute__5RavenFv");
    assert_eq!(entry["demangled"], "Raven::Execute(void)");
    assert_eq!(entry["class"], "Raven");
    assert_eq!(entry["method"], "Execute");
    assert_eq!(entry["const"], false);
}

/// DEMANGLE-1
#[test]
fn demangle_1_each_parameter_type_is_kept_apart_in_order() {
    let entry = demangle(
        "CreateHitMarkFx__15EntityBaseClassFPA4_fQ215EntityBaseClass14eHitObjectTypeQ215EntityBaseClass14eHitWeaponTypeb",
    );
    assert_eq!(entry["class"], "EntityBaseClass");
    assert_eq!(entry["method"], "CreateHitMarkFx");
    assert_eq!(
        entry["params"],
        json!([
            "float(*)[4]",
            "EntityBaseClass::eHitObjectType",
            "EntityBaseClass::eHitWeaponType",
            "bool"
        ])
    );
}

/// DEMANGLE-1
#[test]
fn demangle_1_constructors_destructors_and_operators_are_named() {
    // (symbol, demangled, class, method, params)
    let cases = [
        (
            "__ct__6PArrayFv",
            "PArray::PArray(void)",
            "PArray",
            "PArray",
            json!([]),
        ),
        (
            "__dt__6PArrayFv",
            "PArray::~PArray(void)",
            "PArray",
            "~PArray",
            json!([]),
        ),
        (
            "__pl__5PVec3FR5PVec3",
            "PVec3::operator+(PVec3&)",
            "PVec3",
            "operator+",
            json!(["PVec3&"]),
        ),
        (
            "__nw__FUi",
            "operator new(unsigned int)",
            "",
            "operator new",
            json!(["unsigned int"]),
        ),
        (
            "__nwa__FUi",
            "operator new[](unsigned int)",
            "",
            "operator new[]",
            json!(["unsigned int"]),
        ),
        (
            "__dl__FPv",
            "operator delete(void*)",
            "",
            "operator delete",
            json!(["void*"]),
        ),
    ];
    for (symbol, demangled, class, method, params) in cases {
        let entry = demangle(symbol);
        assert_eq!(entry["demangled"], demangled, "{symbol}");
        let class = if class.is_empty() {
            Value::Null
        } else {
            json!(class)
        };
        assert_eq!(entry["class"], class, "{symbol}");
        assert_eq!(entry["method"], method, "{symbol}");
        assert_eq!(entry["params"], params, "{symbol}");
        assert_eq!(
            entry["virtual"],
            Value::Null,
            "{symbol}: CodeWarrior marks no virtuals"
        );
    }
}

/// DEMANGLE-1
#[test]
fn demangle_1_a_vtable_and_a_static_member_are_data_not_functions() {
    let vtable = demangle("__vt__6Player");
    assert_eq!(vtable["scheme"], "codewarrior");
    assert_eq!(vtable["class"], "Player");
    assert_eq!(vtable["params"], Value::Null);
    assert_eq!(vtable["virtual"], Value::Null);
    assert_eq!(vtable["static"], Value::Null);

    let member = demangle("mpEntMgr__15EntityBaseClass");
    assert_eq!(member["class"], "EntityBaseClass");
    assert_eq!(member["method"], "mpEntMgr");
    assert_eq!(member["params"], Value::Null);
    assert_eq!(member["static"], true);
}

/// DEMANGLE-2
#[test]
fn demangle_2_a_public_virtual_member_is_virtual() {
    let entry = demangle("?F@Base@@UAEXXZ");
    assert_eq!(entry["scheme"], "msvc");
    assert_eq!(entry["class"], "Base");
    assert_eq!(entry["method"], "F");
    assert_eq!(entry["params"], json!([]));
    assert_eq!(entry["virtual"], true);
    assert_eq!(entry["static"], false);
    assert_eq!(entry["const"], false);
}

/// DEMANGLE-2
#[test]
fn demangle_2_const_and_static_come_from_the_member_encoding() {
    let konst = demangle("?g@Base@@QBEHXZ");
    assert_eq!(konst["const"], true);
    assert_eq!(konst["virtual"], false);
    assert_eq!(konst["static"], false);

    let stat = demangle("?s@Base@@SAHH@Z");
    assert_eq!(stat["static"], true);
    assert_eq!(stat["const"], false);
    assert_eq!(stat["params"], json!(["int"]));
}

/// DEMANGLE-3
#[test]
fn demangle_3_an_itanium_const_method_has_class_method_and_params() {
    let entry = demangle("_ZNK3foo3barEi");
    assert_eq!(entry["scheme"], "itanium");
    assert_eq!(entry["demangled"], "foo::bar(int) const");
    assert_eq!(entry["class"], "foo");
    assert_eq!(entry["method"], "bar");
    assert_eq!(entry["params"], json!(["int"]));
    assert_eq!(entry["const"], true);
}

/// DEMANGLE-3
#[test]
fn demangle_3_itanium_leaves_virtual_and_static_unknown() {
    let entry = demangle("_ZN3foo3barEiPKc");
    assert_eq!(entry["params"], json!(["int", "char const*"]));
    assert_eq!(entry["const"], false);
    assert_eq!(entry["virtual"], Value::Null);
    assert_eq!(entry["static"], Value::Null);
}

/// DEMANGLE-3
#[test]
fn demangle_3_template_arguments_do_not_split_the_parameters() {
    let entry = demangle("_ZN3foo3barESt6vectorIiSaIiEEi");
    assert_eq!(entry["method"], "bar");
    assert_eq!(
        entry["params"],
        json!(["std::vector<int, std::allocator<int> >", "int"])
    );
}

/// DEMANGLE-4
#[test]
fn demangle_4_a_plain_c_name_is_not_mangled_and_not_an_error() {
    let world = World::new();
    let run = world.rbit(&["demangle", "main"]);
    let entry = &succeeds(&run)[0];
    assert_eq!(entry["symbol"], "main");
    assert_eq!(entry["mangled"], false);
    for key in ["scheme", "demangled", "class", "method", "params"] {
        assert_eq!(entry[key], Value::Null, "{key}");
    }
}

/// DEMANGLE-4
#[test]
fn demangle_4_symbols_are_reported_in_the_order_given() {
    let world = World::new();
    let run = world.rbit(&["demangle", "main", "__nw__FUi", "_start"]);
    let list = succeeds(&run).as_array().expect("an array");
    let seen: Vec<_> = list
        .iter()
        .map(|entry| (&entry["symbol"], &entry["mangled"]))
        .collect();
    assert_eq!(
        seen,
        [
            (&json!("main"), &json!(false)),
            (&json!("__nw__FUi"), &json!(true)),
            (&json!("_start"), &json!(false))
        ]
    );
}

/// DEMANGLE-5
#[test]
fn demangle_5_every_entry_carries_every_key() {
    let keys = [
        "symbol",
        "mangled",
        "scheme",
        "demangled",
        "class",
        "method",
        "params",
        "const",
        "static",
        "virtual",
    ];
    for symbol in ["main", "__nw__FUi", "?F@Base@@UAEXXZ", "_ZNK3foo3barEi"] {
        let entry = demangle(symbol);
        let object = entry.as_object().expect("an object");
        let mut found: Vec<_> = object.keys().map(String::as_str).collect();
        found.sort_unstable();
        let mut want = keys.to_vec();
        want.sort_unstable();
        assert_eq!(found, want, "{symbol}");
    }
}

/// DEMANGLE-5
#[test]
fn demangle_5_a_flag_the_scheme_does_not_encode_is_null_not_false() {
    let entry = demangle("__nw__FUi");
    assert_eq!(entry["const"], Value::Null);
    assert_eq!(entry["static"], Value::Null);
    assert_eq!(entry["virtual"], Value::Null);
}
