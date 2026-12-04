//! Unit tests for reading and rewriting mangled externs.

use super::lex::{mask, open_before, split};
use super::{Kind, Sizes, Texts, calls, declared, plan, removal, survey, use_count};

fn texts(files: &[(&str, &str)]) -> Texts {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

/// A 32-bit target's scalar and pointer sizes, as a project's `[tidy.sizes]` would give them.
fn sizes() -> Sizes {
    [
        ("char", 1),
        ("bool", 1),
        ("short", 2),
        ("int", 4),
        ("long", 4),
        ("float", 4),
        ("double", 8),
        ("long long", 8),
        ("pointer", 4),
    ]
    .into_iter()
    .map(|(name, size)| (name.to_owned(), size))
    .collect()
}

/// The text of `file` after the first rewrite of `symbol`'s `k`-th use there.
fn rewritten(files: &Texts, symbol: &str, file: &str, k: usize) -> Result<String, String> {
    let infos = survey(files);
    plan(files, &infos, &sizes(), symbol, file, k).map(|edit| edit.texts[file].clone())
}

const ARRAY: &str = "class PArray {\npublic:\n    int n;\n};\n";

#[test]
fn mask_blanks_comments_and_literals_and_keeps_offsets() {
    let text = "a /* b */ \"c\" // d\ne 'f'";

    let masked = mask(text);

    assert_eq!(masked.len(), text.len());
    assert_eq!(masked, "a         \" \"     \ne ' '");
}

#[test]
fn split_cuts_at_top_level_commas_only() {
    let text = "f(a, g(b, c), \"x,y\")";
    let masked = mask(text);
    let open = masked.find('(').expect("open");
    let close = masked.len() - 1;

    let pieces: Vec<&str> = split(&masked, open + 1, close, b',')
        .into_iter()
        .map(|(from, to)| &text[from..to])
        .collect();

    assert_eq!(pieces, ["a", "g(b, c)", "\"x,y\""]);
    assert_eq!(split(&masked, 0, 0, b','), []);
}

#[test]
fn open_before_finds_matching_bracket() {
    let masked = "x((a)(b))";

    assert_eq!(open_before(masked, 8), Some(1));
    assert_eq!(open_before(masked, 4), Some(2));
}

#[test]
fn survey_reads_only_mangled_extern_c_declarations() {
    let files = texts(&[(
        "a.cpp",
        "extern \"C\" void Add__6PArrayFPv(void*, void*);\nextern \"C\" int plain(int);\n// extern \"C\" void Gone__6PArrayFv(void*);\nextern \"C++\" void Other__6PArrayFv(void*);\nextern \"C\" int sCount__5Class;\n",
    )]);

    let infos = survey(&files);

    let names: Vec<&String> = infos.keys().collect();
    assert_eq!(names, ["Add__6PArrayFPv", "sCount__5Class"]);
    assert_eq!(infos["Add__6PArrayFPv"].kind, Kind::Method);
    assert_eq!(infos["Add__6PArrayFPv"].class(), Some("PArray"));
    assert_eq!(infos["Add__6PArrayFPv"].line(), 1);
    assert_eq!(infos["sCount__5Class"].kind, Kind::StaticData);
}

#[test]
fn survey_names_kind_of_each_form_and_why_some_stay() {
    let files = texts(&[(
        "a.cpp",
        "extern \"C\" void* __nw__FUi(unsigned);\nextern \"C\" void* __nwa__FUi(unsigned);\nextern \"C\" void* __ct__7PhysicsFv(void*);\nextern \"C\" void __dt__6PArrayFv(void*, int);\nextern \"C\" int Count__6PArrayFv(void*);\nextern \"C\" int Make__6PArrayFv(void);\nextern \"C\" void __dl__FPv(void*);\nextern \"C\" void* __nw__Q23std3FooFUi(unsigned);\nextern \"C\" int Run__Q23std3FooFv(void*);\n",
    )]);

    let infos = survey(&files);

    let kind = |name: &str| infos[name].kind;
    assert_eq!(kind("__nw__FUi"), Kind::New);
    assert_eq!(kind("__nwa__FUi"), Kind::NewArray);
    assert_eq!(kind("__ct__7PhysicsFv"), Kind::Constructor);
    assert_eq!(kind("__dt__6PArrayFv"), Kind::Destructor);
    assert_eq!(kind("Count__6PArrayFv"), Kind::Method);
    assert_eq!(kind("Make__6PArrayFv"), Kind::StaticMethod);
    assert!(
        infos["__dl__FPv"]
            .skip
            .as_deref()
            .is_some_and(|why| why.contains("delete"))
    );
    assert!(
        infos["Run__Q23std3FooFv"]
            .skip
            .as_deref()
            .is_some_and(|why| why.contains("nested"))
    );
}

#[test]
fn calls_lists_each_call_with_line_and_counts_other_uses() {
    let files = texts(&[(
        "a.cpp",
        "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(void* p) {\n    Add__6PArrayFPv(p,\n        p);\n    void* q = (void*)Add__6PArrayFPv;\n    p->Add__6PArrayFPv(1);\n}\n",
    )]);

    let (found, others) = calls(&files, "Add__6PArrayFPv");

    assert_eq!(found.len(), 1);
    assert_eq!((found[0].file.as_str(), found[0].line), ("a.cpp", 3));
    assert_eq!(found[0].text, "Add__6PArrayFPv(p, p)");
    assert_eq!(others, 1);
    assert_eq!(use_count(&files, "a.cpp", "Add__6PArrayFPv"), 2);
}

#[test]
fn declared_tells_definition_from_forward_declaration_and_enum() {
    let files = texts(&[
        (
            "a.h",
            "class Fwd;\nenum class Hue { Red };\nstruct Full : Base { int x; };\n",
        ),
        ("b.h", "class Full2 {};\n"),
    ]);

    assert!(declared(&files, "Fwd").found);
    assert!(!declared(&files, "Fwd").defined);
    assert!(!declared(&files, "Hue").found);
    assert_eq!(declared(&files, "Full").file.as_deref(), Some("a.h"));
    assert!(declared(&files, "Full2").defined);
    assert!(!declared(&files, "Nothing").found);
}

#[test]
fn method_call_becomes_cast_arrow_call_and_class_gains_declaration() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(char* m_unk2B4, void* pNew) {\n    Add__6PArrayFPv((char*)m_unk2B4 + 0x14, pNew);\n}\n",
        ),
    ]);
    let infos = survey(&files);

    let edit = plan(&files, &infos, &sizes(), "Add__6PArrayFPv", "a.cpp", 0).expect("a rewrite");

    assert!(
        edit.texts["a.cpp"].contains("    ((PArray*)((char*)m_unk2B4 + 0x14))->Add(pNew);\n"),
        "{}",
        edit.texts["a.cpp"]
    );
    assert!(
        edit.texts["a.h"].contains("public:\n    void Add(void*);\n};"),
        "{}",
        edit.texts["a.h"]
    );
    assert_eq!(edit.before, "Add__6PArrayFPv((char*)m_unk2B4 + 0x14, pNew)");
    assert_eq!(edit.line, 3);
}

#[test]
fn const_method_keeps_const_on_pointer_and_declaration() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" int Size__6PArrayCFv(void*);\nint f(void* p) { return Size__6PArrayCFv(p); }\n",
        ),
    ]);

    let after = rewritten(&files, "Size__6PArrayCFv", "a.cpp", 0).expect("a rewrite");
    let infos = survey(&files);
    let header = &plan(&files, &infos, &sizes(), "Size__6PArrayCFv", "a.cpp", 0)
        .expect("a rewrite")
        .texts["a.h"];

    assert!(after.contains("((const PArray*)(p))->Size()"), "{after}");
    assert!(header.contains("int Size() const;"), "{header}");
}

#[test]
fn method_class_already_declares_is_not_declared_twice() {
    let files = texts(&[
        ("a.h", "class PArray {\npublic:\n    void Add(void*);\n};\n"),
        (
            "a.cpp",
            "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(void* p) { Add__6PArrayFPv(p, p); }\n",
        ),
    ]);
    let infos = survey(&files);

    let edit = plan(&files, &infos, &sizes(), "Add__6PArrayFPv", "a.cpp", 0).expect("a rewrite");

    assert!(!edit.texts.contains_key("a.h"));
}

#[test]
fn virtual_method_is_called_qualified_so_it_stays_direct_call() {
    let files = texts(&[
        (
            "a.h",
            "class Base {\npublic:\n    virtual void Run();\n};\n",
        ),
        (
            "a.cpp",
            "extern \"C\" void Run__4BaseFv(void*);\nvoid f(void* p) { Run__4BaseFv(p); }\n",
        ),
    ]);

    let after = rewritten(&files, "Run__4BaseFv", "a.cpp", 0).expect("a rewrite");

    assert!(after.contains("((Base*)(p))->Base::Run()"), "{after}");
}

#[test]
fn declaring_method_virtual_in_base_is_refused() {
    let files = texts(&[
        (
            "a.h",
            "class Base {\npublic:\n    virtual void Run();\n};\nclass Kid : public Base {\npublic:\n    int x;\n};\n",
        ),
        (
            "a.cpp",
            "extern \"C\" void Run__3KidFv(void*);\nvoid f(void* p) { Run__3KidFv(p); }\n",
        ),
    ]);

    let why = rewritten(&files, "Run__3KidFv", "a.cpp", 0).expect_err("refused");

    assert!(why.contains("virtual"), "{why}");
}

#[test]
fn class_without_body_in_project_is_refused() {
    let forward = texts(&[(
        "a.cpp",
        "class PArray;\nextern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(void* p) { Add__6PArrayFPv(p, p); }\n",
    )]);
    let absent = texts(&[(
        "a.cpp",
        "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(void* p) { Add__6PArrayFPv(p, p); }\n",
    )]);

    assert!(
        rewritten(&forward, "Add__6PArrayFPv", "a.cpp", 0)
            .expect_err("refused")
            .contains("forward")
    );
    assert!(
        rewritten(&absent, "Add__6PArrayFPv", "a.cpp", 0)
            .expect_err("refused")
            .contains("no declaration")
    );
}

#[test]
fn use_that_is_not_call_is_left() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid* g = (void*)Add__6PArrayFPv;\n",
        ),
    ]);

    let why = rewritten(&files, "Add__6PArrayFPv", "a.cpp", 0).expect_err("refused");

    assert!(why.contains("without a call"), "{why}");
}

#[test]
fn static_method_becomes_scoped_call() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" int Make__6PArrayFi(int);\nint f() { return Make__6PArrayFi(3); }\n",
        ),
    ]);
    let infos = survey(&files);

    let edit = plan(&files, &infos, &sizes(), "Make__6PArrayFi", "a.cpp", 0).expect("a rewrite");

    assert!(
        edit.texts["a.cpp"].contains("return PArray::Make(3);"),
        "{}",
        edit.texts["a.cpp"]
    );
    assert!(
        edit.texts["a.h"].contains("static int Make(int);"),
        "{}",
        edit.texts["a.h"]
    );
}

#[test]
fn constructor_over_new_call_becomes_new_and_drops_cast() {
    let files = texts(&[
        ("a.h", "class Physics {\npublic:\n    int x;\n};\n"),
        (
            "a.cpp",
            "extern \"C\" void* __nw__FUi(unsigned);\nextern \"C\" void* __ct__7PhysicsFv(void*);\nvoid f() {\n    Physics* p = (Physics*)__ct__7PhysicsFv(__nw__FUi(0x40));\n}\n",
        ),
    ]);
    let infos = survey(&files);

    let edit = plan(&files, &infos, &sizes(), "__ct__7PhysicsFv", "a.cpp", 0).expect("a rewrite");

    assert!(
        edit.texts["a.cpp"].contains("Physics* p = new Physics();"),
        "{}",
        edit.texts["a.cpp"]
    );
    assert_eq!(edit.consumed, ["__nw__FUi"]);
    assert!(
        edit.texts["a.h"].contains("Physics();"),
        "{}",
        edit.texts["a.h"]
    );
}

#[test]
fn constructor_on_existing_storage_is_refused() {
    let files = texts(&[
        ("a.h", "class Physics {\npublic:\n    int x;\n};\n"),
        (
            "a.cpp",
            "extern \"C\" void* __ct__7PhysicsFv(void*);\nvoid f(void* mem) { __ct__7PhysicsFv(mem); }\n",
        ),
    ]);

    let why = rewritten(&files, "__ct__7PhysicsFv", "a.cpp", 0).expect_err("refused");

    assert!(why.contains("placement"), "{why}");
}

#[test]
fn destructor_call_keeps_null_test_and_gains_braces() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" void __dt__6PArrayFv(void*, int);\nvoid f(PArray* p, void* q) {\n    if (p) __dt__6PArrayFv(p, 1);\n    __dt__6PArrayFv(q, 1);\n}\n",
        ),
    ]);

    let typed = rewritten(&files, "__dt__6PArrayFv", "a.cpp", 0).expect("a rewrite");
    let cast = rewritten(&files, "__dt__6PArrayFv", "a.cpp", 1).expect("a rewrite");

    assert!(typed.contains("if (p) { delete p; }"), "{typed}");
    assert!(cast.contains("    delete (PArray*)(q);\n"), "{cast}");
}

#[test]
fn destructor_with_another_flag_or_used_as_value_is_refused() {
    let files = texts(&[
        ("a.h", ARRAY),
        (
            "a.cpp",
            "extern \"C\" void __dt__6PArrayFv(void*, int);\nvoid f(PArray* p) {\n    __dt__6PArrayFv(p, 3);\n    g(__dt__6PArrayFv(p, 1));\n    int x = (int)__dt__6PArrayFv(p, 1);\n}\n",
        ),
    ]);

    assert!(
        rewritten(&files, "__dt__6PArrayFv", "a.cpp", 0)
            .expect_err("refused")
            .contains("flag")
    );
    assert!(
        rewritten(&files, "__dt__6PArrayFv", "a.cpp", 1)
            .expect_err("refused")
            .contains("expression")
    );
    assert!(
        rewritten(&files, "__dt__6PArrayFv", "a.cpp", 2)
            .expect_err("refused")
            .contains("does not start a statement")
    );
}

#[test]
fn array_allocation_with_known_element_size_becomes_new_array() {
    let files = texts(&[(
        "a.cpp",
        "extern \"C\" void* __nwa__FUi(unsigned);\nvoid f(int n) {\n    char** a = (char**)__nwa__FUi(n * 4);\n    short* b = (short*)__nwa__FUi(2 * (n + 1));\n    Foo* c = (Foo*)__nwa__FUi(n * 12);\n}\n",
    )]);

    let first = rewritten(&files, "__nwa__FUi", "a.cpp", 0).expect("a rewrite");
    let second = rewritten(&files, "__nwa__FUi", "a.cpp", 1).expect("a rewrite");
    let class = rewritten(&files, "__nwa__FUi", "a.cpp", 2).expect_err("refused");

    assert!(first.contains("char** a = new char*[n];"), "{first}");
    assert!(
        second.contains("short* b = new short[(n + 1)];"),
        "{second}"
    );
    assert!(class.contains("not known"), "{class}");
}

#[test]
fn static_data_becomes_scoped_member_and_class_declares_it() {
    let files = texts(&[
        ("a.h", "class Counter {\npublic:\n    int x;\n};\n"),
        (
            "a.cpp",
            "extern \"C\" int sCount__7Counter;\nvoid f() { sCount__7Counter = sCount__7Counter + 1; }\n",
        ),
    ]);
    let infos = survey(&files);

    let edit = plan(&files, &infos, &sizes(), "sCount__7Counter", "a.cpp", 1).expect("a rewrite");

    assert!(
        edit.texts["a.cpp"].contains("sCount__7Counter = Counter::sCount + 1;"),
        "{}",
        edit.texts["a.cpp"]
    );
    assert!(
        edit.texts["a.h"].contains("static int sCount;"),
        "{}",
        edit.texts["a.h"]
    );
}

#[test]
fn declaration_goes_once_nothing_uses_it_and_not_before() {
    let used = texts(&[(
        "a.cpp",
        "extern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f(void* p) { Add__6PArrayFPv(p, p); }\n",
    )]);
    let spare = texts(&[(
        "a.cpp",
        "#include \"a.h\"\nextern \"C\" void Add__6PArrayFPv(void*, void*);\nvoid f() {}\n",
    )]);

    assert!(removal(&used, "Add__6PArrayFPv", "a.cpp", &[]).is_none());
    let edit = removal(&spare, "Add__6PArrayFPv", "a.cpp", &[]).expect("a removal");
    assert_eq!(edit.texts["a.cpp"], "#include \"a.h\"\nvoid f() {}\n");
}

#[test]
fn header_declaration_stays_while_another_file_uses_it() {
    let files = texts(&[
        ("a.h", "extern \"C\" void Add__6PArrayFPv(void*, void*);\n"),
        ("a.cpp", "void f(void* p) { Add__6PArrayFPv(p, p); }\n"),
    ]);
    let headers = vec!["h".to_owned()];

    assert!(removal(&files, "Add__6PArrayFPv", "a.h", &headers).is_none());
}
