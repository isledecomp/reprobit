"""Strict and deterministic JSON helpers.

The standard :mod:`json` decoder silently accepts duplicate object keys and
non-finite numbers.  Both behaviours are dangerous for signed build evidence:
two readers can otherwise interpret the same bytes differently.
"""

from __future__ import annotations

import json
from collections.abc import Mapping
from enum import Enum
from pathlib import Path
from typing import Any, TypeAlias, cast

from pydantic import BaseModel

JsonScalar: TypeAlias = bool | int | float | str | None
JsonValue: TypeAlias = JsonScalar | list["JsonValue"] | dict[str, "JsonValue"]


class StrictJSONError(ValueError):
    """Base class for JSON that cannot be used as canonical evidence."""


class DuplicateKeyError(StrictJSONError):
    """Raised when a JSON object contains the same member name twice."""

    def __init__(self, key: str) -> None:
        super().__init__(f"duplicate JSON object key: {key!r}")
        self.key = key


class NonFiniteNumberError(StrictJSONError):
    """Raised for NaN and infinite values."""


def _object_from_pairs(pairs: list[tuple[str, JsonValue]]) -> dict[str, JsonValue]:
    result: dict[str, JsonValue] = {}
    for key, value in pairs:
        if key in result:
            raise DuplicateKeyError(key)
        result[key] = value
    return result


def _reject_constant(value: str) -> JsonValue:
    raise NonFiniteNumberError(f"non-finite JSON number: {value}")


def strict_loads(data: str | bytes | bytearray) -> JsonValue:
    """Decode JSON while rejecting duplicates and non-finite values."""

    try:
        decoded = json.loads(
            data,
            object_pairs_hook=_object_from_pairs,
            parse_constant=_reject_constant,
        )
    except (DuplicateKeyError, NonFiniteNumberError):
        raise
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        raise StrictJSONError(str(exc)) from exc
    return cast(JsonValue, decoded)


def strict_load(path: str | Path) -> JsonValue:
    """Read a UTF-8 JSON file through :func:`strict_loads`."""

    source = Path(path)
    try:
        return strict_loads(source.read_bytes())
    except OSError as exc:
        raise StrictJSONError(f"cannot read {source}: {exc}") from exc


def strict_load_bytes(path: str | Path) -> bytes:
    """Return a JSON file's bytes as UTF-8 after :func:`strict_loads` has accepted them.

    Callers that hand the document to a typed JSON validator need the strict
    decoder only as a gate: it rejects duplicate keys, non-finite numbers, and
    malformed text with the same errors as :func:`strict_load`, but the decoded
    object is discarded so the document is not re-serialized before the second
    parser reads it. A file that :mod:`json` would read through its encoding
    detection (a UTF-8 byte-order mark, UTF-16, or UTF-32) is transcoded to
    plain UTF-8 so the second parser accepts exactly what the first did.
    """

    source = Path(path)
    try:
        data = source.read_bytes()
    except OSError as exc:
        raise StrictJSONError(f"cannot read {source}: {exc}") from exc
    strict_loads(data)
    encoding = json.detect_encoding(data)
    if encoding != "utf-8":
        data = data.decode(encoding, "surrogatepass").encode("utf-8", "surrogatepass")
    return data


def _plain(value: Any) -> object:
    """Convert a value that the JSON encoder does not know."""

    if isinstance(value, BaseModel):
        return value.model_dump(
            mode="json", by_alias=True, exclude_none=True, exclude_computed_fields=True
        )
    if isinstance(value, Enum):
        return value.value
    if isinstance(value, Path):
        return value.as_posix()
    if isinstance(value, Mapping):
        plain = dict(value)
        _require_text_keys(plain)
        return plain
    raise TypeError(f"value of type {type(value).__name__} is not JSON serializable")


def _require_text_keys(value: object) -> None:
    """Refuse other keys, which the JSON encoder would silently turn into text."""

    if isinstance(value, dict):
        for key, item in value.items():
            if not isinstance(key, str):
                raise TypeError(f"JSON object key must be str, got {type(key).__name__}")
            _require_text_keys(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            _require_text_keys(item)


def canonical_json(value: Any) -> bytes:
    """Return stable UTF-8 JSON bytes with one trailing newline."""

    _require_text_keys(value)
    encoded = json.dumps(
        value,
        ensure_ascii=False,
        allow_nan=False,
        separators=(",", ":"),
        sort_keys=True,
        default=_plain,
    )
    return (encoded + "\n").encode("utf-8")


__all__ = [
    "DuplicateKeyError",
    "JsonScalar",
    "JsonValue",
    "NonFiniteNumberError",
    "StrictJSONError",
    "canonical_json",
    "strict_load",
    "strict_load_bytes",
    "strict_loads",
]
