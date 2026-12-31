"""Facts about a file's contents are worked out once."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any, cast

import pytest

import reprobit.classic.compiler_epoch as compiler_epoch
import reprobit.classic.source_overlay_claims as claims
from reprobit.classic.semantic_contracts import CleanSourceInput
from reprobit.classic.source_overlay import _token_census
from reprobit.classic.source_proofs import cache_by_digest, iter_source_overlay_tokens
from reprobit.model import Digest


def test_each_content_is_computed_once() -> None:
    calls: list[bytes] = []

    @cache_by_digest
    def size(payload: bytes) -> int:
        calls.append(payload)
        return len(payload)

    assert size(b"xx") == size(bytes(bytearray(b"xx"))) == 2
    assert size(b"xx", Digest.from_bytes(b"xx")) == 2
    assert size(b"y") == 1
    assert calls == [b"xx", b"y"]


def test_token_counts_add_up_over_files() -> None:
    payloads = (b"int a = a; // a\n", b'a "a" /* a */ b', b"int a = a; // a\n")
    expected: dict[str, int] = {}
    for payload in payloads:
        for token, _start, _end in iter_source_overlay_tokens(payload):
            expected[token] = expected.get(token, 0) + 1
    assert _token_census(payloads) == expected
    assert expected["a"] == 5


# The last three are not C names, but the lexer ends its number token there.
@pytest.mark.parametrize("payload", [b"_foo", b"x+_foo(", b"1_foo", b"0x1f_foo", b"1.bar_foo"])
def test_toolchain_names_are_exactly_the_lexer_tokens(
    payload: bytes, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(compiler_epoch, "_toolchain_include_roots", lambda _bundle: ("include",))

    def member(reference: str, text: bytes) -> object:
        return SimpleNamespace(reference=reference, payload=text, digest=Digest.from_bytes(text))

    members = [
        member("toolchain/include/hit.h", payload),
        member("toolchain/include/miss.h", b'// _foo\n"_foo" x_foo _foo2'),
        member("toolchain/bin/other.h", payload),
        member("source/own.h", payload),
    ]
    origins = compiler_epoch._namespace_global_declaration_origins(
        cast(Any, members), bundle=cast(Any, None), identifiers=frozenset({"_foo", "absent"})
    )
    assert origins == {("toolchain/include/hit.h", "_foo")}


def test_a_typedef_is_found_only_where_its_name_is_a_token() -> None:
    sources = {
        name: CleanSourceInput(name, text)
        for name, text in {
            "a.h": b"typedef unsigned long COUNT;\n",
            "b.h": b"/* typedef char COUNT; */ typedef int COUNTER;\n",
        }.items()
    }
    assert claims._typedef_underlyings(sources, "COUNT") == {("unsigned", "long")}
    assert claims._typedef_underlyings(sources, "ABSENT") == set()
