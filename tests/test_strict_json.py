from __future__ import annotations

from enum import Enum
from pathlib import Path
from types import MappingProxyType

import pytest

from reprobit.model import Digest
from reprobit.strict_json import canonical_json


class _Color(Enum):
    RED = "red"


def test_canonical_json_converts_the_types_evidence_uses() -> None:
    digest = Digest(value="0" * 64)
    value = {
        "tuple": (1, None, True),
        "path": Path("a/b"),
        "enum": _Color.RED,
        "mapping": MappingProxyType({"é": 1.5}),
        "model": digest,
    }
    assert (
        canonical_json(value)
        == (
            '{"enum":"red","mapping":{"é":1.5},"model":{"algorithm":"sha256","value":"'
            + "0" * 64
            + '"},"path":"a/b","tuple":[1,null,true]}\n'
        ).encode()
    )


@pytest.mark.parametrize(
    "value",
    (
        float("nan"),
        float("inf"),
        {1: "number key"},
        {None: "null key"},
        {1: "a", "1": "b"},
        MappingProxyType({1: "number key"}),
        {"set"},
        b"bytes",
        object(),
    ),
    ids=lambda value: type(value).__name__,
)
def test_canonical_json_refuses_what_json_cannot_hold(value: object) -> None:
    for nested in (value, {"a": [value]}, {"a": MappingProxyType({"b": (value,)})}):
        with pytest.raises((TypeError, ValueError)):
            canonical_json(nested)
