from __future__ import annotations

import pytest

from reprobit.classic.identifier_renames import (
    identifier_edit,
    map_identifier_range,
    map_identifier_seat,
    rename_symbol_text,
    retired_identifier_renames,
)

_BEFORE = b"int Widget::FUN_1000(int p_unk0x08)\n{\n\treturn m_unk0x08 + p_unk0x08; // sum\n}\n"
_AFTER = b"int Widget::ComputeTotal(int p_offset)\n{\n\treturn m_total + p_offset; // total\n}\n"


def test_identifier_respelling_is_an_identifier_edit() -> None:
    edit = identifier_edit(_BEFORE, _AFTER)
    assert edit is not None
    assert edit.respellings() == {
        ("FUN_1000", "ComputeTotal"),
        ("p_unk0x08", "p_offset"),
        ("m_unk0x08", "m_total"),
    }


def test_comments_and_whitespace_may_change_freely() -> None:
    edit = identifier_edit(b"int a; // one\n", b"int   a;\n\n/* two */\n")
    assert edit is not None
    assert edit.respellings() == frozenset()


@pytest.mark.parametrize(
    "after",
    [
        b"int a;\nint b;\n",  # inserted tokens
        b"int a = 1;\n",  # inserted tokens
        b"int a(;\n",  # punctuation replaced
        b'char* a = "y";\n',  # literal changed
    ],
)
def test_any_other_change_is_not_an_identifier_edit(after: bytes) -> None:
    before = b'char* a = "x";\n' if after.startswith(b"char") else b"int a;\n"
    assert identifier_edit(before, after) is None


def test_a_respelling_chain_is_not_an_identifier_edit() -> None:
    assert identifier_edit(b"int b; int a; int b;", b"int a; int c; int b;") is None


def test_number_literals_are_not_identifiers() -> None:
    assert identifier_edit(b"int a = 0x10;\n", b"int a = 0x20;\n") is None


def test_a_token_range_keeps_its_token_positions() -> None:
    edit = identifier_edit(_BEFORE, _AFTER)
    assert edit is not None
    start = _BEFORE.index(b"{")
    end = _BEFORE.index(b"}") + 1
    mapped = map_identifier_range(edit, start, end)
    assert mapped is not None
    assert _AFTER[mapped[0] : mapped[1]] == _AFTER[_AFTER.index(b"{") : _AFTER.index(b"}") + 1]


def test_a_range_keeps_its_unchanged_padding() -> None:
    before = b"int a;\n\tint b;\n"
    after = b"int a;\n\tint c;\n"
    edit = identifier_edit(before, after)
    assert edit is not None
    start = before.index(b"\tint")
    mapped = map_identifier_range(edit, start, len(before))
    assert mapped == (after.index(b"\tint"), len(after))


def test_a_reshuffle_is_not_consistent_but_per_scope_renames_are() -> None:
    partial = identifier_edit(b"int a; int b; int a;", b"int c; int b; int a;")
    assert partial is not None
    assert not partial.consistent(0, partial.token_count)
    assert map_identifier_range(partial, 0, 20) is None

    per_scope = identifier_edit(
        b"struct A { int m_unk0x3c; }; struct B { int m_unk0x3c; };",
        b"struct A { int m_first; }; struct B { int m_second; };",
    )
    assert per_scope is not None
    assert not per_scope.consistent(0, per_scope.token_count)
    first_stop = per_scope.token_span(0, per_scope.before.index(b"};") + 2)[1]
    assert per_scope.consistent(0, first_stop)


def test_a_range_whose_padding_moved_is_refused() -> None:
    before = b"int a;\n\tint b;\n"
    after = b"int a;\n  int c;\n"
    edit = identifier_edit(before, after)
    assert edit is not None
    assert map_identifier_range(edit, before.index(b"\tint"), len(before)) is None


def test_a_range_that_splits_a_token_is_refused() -> None:
    edit = identifier_edit(b"int alpha;\n", b"int omega;\n")
    assert edit is not None
    assert map_identifier_range(edit, 5, 10) is None


def test_a_gap_only_range_maps_only_when_the_gap_is_unchanged() -> None:
    edit = identifier_edit(b"int a;\n\nint b;\n", b"int c;\n\nint b;\n")
    assert edit is not None
    assert map_identifier_range(edit, 6, 8) == (6, 8)
    moved = identifier_edit(b"int a;\n\nint b;\n", b"int c;\n\n\nint b;\n")
    assert moved is not None
    assert map_identifier_range(moved, 6, 8) is None


def test_a_seat_keeps_its_newline_ordinal_when_the_gap_changes() -> None:
    before = b"int a; // x\nint b;\n"
    after = b"int c; // longer comment\nint b;\n"
    edit = identifier_edit(before, after)
    assert edit is not None
    seat = before.index(b"\n") + 1
    assert map_identifier_seat(edit, seat) == after.index(b"\n") + 1


def test_a_seat_is_refused_when_the_gap_gains_a_newline() -> None:
    before = b"int a;\nint b;\n"
    after = b"int c;\n\nint b;\n"
    edit = identifier_edit(before, after)
    assert edit is not None
    assert map_identifier_seat(edit, before.index(b"\n") + 1) is None


def test_a_seat_inside_a_token_is_refused() -> None:
    edit = identifier_edit(b"int alpha;\n", b"int omega;\n")
    assert edit is not None
    assert map_identifier_seat(edit, 6) is None


def test_retired_renames_need_a_gone_identifier_and_one_replacement() -> None:
    first = identifier_edit(
        b"void FUN_1(); int m_unk0x08; int m_unk0x0c;", b"void Run(); int m_size; int m_a;"
    )
    second = identifier_edit(b"void FUN_1(); int m_unk0x0c;", b"void Run(); int m_b;")
    assert first is not None and second is not None
    renames = retired_identifier_renames(
        (first, second),
        frozenset({"void", "int", "Run", "m_size", "m_a", "m_b", "m_unk0x08"}),
    )
    # m_unk0x08 survives elsewhere; m_unk0x0c has two replacements.
    assert renames == {"FUN_1": "Run", "_FUN_1": "_Run"}


def test_a_decorated_spelling_follows_only_when_it_is_not_its_own_identifier() -> None:
    edit = identifier_edit(b"int g_old; int _g_old;", b"int g_new; int _g_old;")
    assert edit is not None
    assert retired_identifier_renames((edit,), frozenset({"int", "g_new", "_g_old"})) == {
        "g_old": "g_new"
    }


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("?FUN_1@Widget@@QAEHH@Z", "?Run@Widget@@QAEHH@Z"),
        ("Widget::FUN_1", "Widget::Run"),
        ("_g_old$S123", "_g_new$S123"),
        ("FUN_1", "Run"),
        ("0xFUN_1 FUN_10", "0xFUN_1 FUN_10"),
        ("?Use@@YAXPAVFUN_1@@@Z", "?Use@@YAXPAVFUN_1@@@Z"),
    ],
)
def test_symbol_text_follows_standalone_identifiers_only(text: str, expected: str) -> None:
    renames = {"FUN_1": "Run", "_g_old": "_g_new", "g_old": "g_new"}
    assert rename_symbol_text(text, renames) == expected
