use super::{split_arguments, split_class, split_params};

#[test]
fn arguments_split_only_at_top_level_commas() {
    assert_eq!(
        split_arguments("std::map<int, char>, void (*)(int, int), int[2]"),
        ["std::map<int, char>", "void (*)(int, int)", "int[2]"]
    );
}

#[test]
fn an_empty_parameter_list_has_no_arguments() {
    assert_eq!(split_arguments("").len(), 0);
}

#[test]
fn the_last_parameter_list_is_found_past_nested_parentheses() {
    assert_eq!(
        split_params("foo::bar(void (*)(int), char) const"),
        Some(("void (*)(int), char", "const"))
    );
    assert_eq!(split_params("vtable for foo"), None);
}

#[test]
fn a_class_ends_at_the_last_scope_outside_template_arguments() {
    assert_eq!(
        split_class("a::b<c::d>::run"),
        (Some("a::b<c::d>".to_owned()), "run".to_owned())
    );
    assert_eq!(split_class("main"), (None, "main".to_owned()));
}
