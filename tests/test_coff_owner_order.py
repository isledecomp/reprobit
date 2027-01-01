from __future__ import annotations

from itertools import product

from reprobit.classic.coff_projection_statements import _owner_order
from reprobit.strict_json import canonical_json


def test_owner_order_matches_canonical_json() -> None:
    names = (
        *("a", "ab", "a!", "a b", 'a"', "a\\", "a\n", "é", "?f@@YAXXZ", "$L", "{", ""),
        {"compiler_local_kind": "label"},
        {"msvc_static_serial_stem": "a"},
        {"msvc_static_serial_stem": "ab"},
    )
    numbers = (0, 1, 2, 5, 10, 12, 100)
    owners = [
        {"name": name, "value": value, "type": kind, "storage": storage}
        for name, value, kind, storage in product(names, numbers, (0, 2, 32), (2, 3, 103))
    ]
    assert sorted(owners, key=_owner_order) == sorted(owners, key=canonical_json)
