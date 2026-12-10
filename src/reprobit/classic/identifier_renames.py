"""Identifier-only source edits and the symbol renames they imply.

An edit that only respells identifiers keeps a file's significant-token stream
the same length and changes nothing but identifier tokens.  Every saved record
that locates source text by significant tokens -- an overlay seat, a pinned
byte range, a function body -- therefore sits at the same token positions in
the edited file: :func:`map_identifier_range` and :func:`map_identifier_seat`
carry such a location across, and refuse whenever the bytes beside it moved in
any other way.

Saved symbol names form one namespace for the whole project, so the renames
:func:`retired_identifier_renames` admits for them are stricter: an identifier
must be gone from every tracked source after the edit, and every edited file
must have respelled it the same way.

Neither step proves an edit harmless.  They only restate where reviewed
records point; the rebuild that follows still has to reproduce every target
exactly and pass every certificate against the fresh objects.
"""

from __future__ import annotations

import re
from bisect import bisect_left, bisect_right
from collections.abc import Iterable, Mapping
from dataclasses import dataclass

from reprobit.classic.source_proofs import source_overlay_tokens

_IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\Z")
_IDENTIFIER_RUN = re.compile(r"(?<![A-Za-z0-9_])[A-Za-z_][A-Za-z0-9_]*")

_Token = tuple[str, int, int]


@dataclass(frozen=True, slots=True)
class IdentifierEdit:
    """One identifier-only edit from a clean preimage to its edited bytes."""

    before: bytes
    after: bytes
    before_tokens: tuple[_Token, ...]
    after_tokens: tuple[_Token, ...]

    @property
    def token_count(self) -> int:
        return len(self.before_tokens)

    def respellings(self) -> frozenset[tuple[str, str]]:
        """Every distinct ``(before, after)`` identifier pair the edit changed."""

        return frozenset(
            (old[0], new[0])
            for old, new in zip(self.before_tokens, self.after_tokens, strict=True)
            if old[0] != new[0]
        )

    def consistent(self, first: int, stop: int) -> bool:
        """Whether tokens ``[first, stop)`` read as a rename, not a reshuffle.

        Inside the span every respelled identifier must take one replacement
        and must not also stay unchanged.  The span is deliberately local:
        member names repeat across classes, so one file may give the same
        identifier different replacements in different places.
        """

        if not 0 <= first <= stop <= len(self.before_tokens):
            return False
        replacement: dict[str, str] = {}
        kept: set[str] = set()
        for index in range(first, stop):
            old = self.before_tokens[index][0]
            new = self.after_tokens[index][0]
            if old == new:
                kept.add(old)
            elif replacement.setdefault(old, new) != new:
                return False
        return not (replacement.keys() & kept)

    def token_span(self, start: int, end: int) -> tuple[int, int]:
        """The token index span wholly inside ``before[start:end]``."""

        starts = [token[1] for token in self.before_tokens]
        first = bisect_left(starts, start)
        stop = first
        while stop < len(self.before_tokens) and self.before_tokens[stop][2] <= end:
            stop += 1
        return first, stop


def identifier_edit(before: bytes, after: bytes) -> IdentifierEdit | None:
    """Return the edit when ``after`` only respells identifiers of ``before``.

    Comments and whitespace may change freely; they carry no tokens.  Any
    other token change, insertion, or removal returns ``None``.  So does a
    respelling chain, where one identifier takes a name that another
    identifier of the same file gives up: that reads as tokens shifting
    past each other rather than as renames.
    """

    before_tokens = source_overlay_tokens(before)
    after_tokens = source_overlay_tokens(after)
    if len(before_tokens) != len(after_tokens):
        return None
    given_up: set[str] = set()
    taken: set[str] = set()
    for old, new in zip(before_tokens, after_tokens, strict=True):
        if old[0] == new[0]:
            continue
        if _IDENTIFIER.match(old[0]) is None or _IDENTIFIER.match(new[0]) is None:
            return None
        given_up.add(old[0])
        taken.add(new[0])
    if given_up & taken:
        return None
    return IdentifierEdit(before, after, before_tokens, after_tokens)


def _gap(tokens: tuple[_Token, ...], boundary: int, size: int) -> tuple[int, int]:
    lower = tokens[boundary - 1][2] if boundary else 0
    upper = tokens[boundary][1] if boundary < len(tokens) else size
    return lower, upper


def map_identifier_seat(edit: IdentifierEdit, offset: int) -> int | None:
    """Carry one byte offset that lies between two tokens across the edit.

    The offset keeps its token boundary.  Inside the gap it keeps its byte
    position when the gap's bytes are unchanged; otherwise it must directly
    follow a newline and keeps that newline's ordinal, which requires the gap
    to hold the same number of newlines before and after the edit.
    """

    starts = [token[1] for token in edit.before_tokens]
    ends = [token[2] for token in edit.before_tokens]
    boundary = bisect_right(ends, offset)
    if boundary < len(starts) and starts[boundary] < offset:
        return None  # inside a token
    lower, upper = _gap(edit.before_tokens, boundary, len(edit.before))
    if not lower <= offset <= upper:
        return None
    new_lower, new_upper = _gap(edit.after_tokens, boundary, len(edit.after))
    old_gap = edit.before[lower:upper]
    new_gap = edit.after[new_lower:new_upper]
    if old_gap == new_gap:
        return new_lower + (offset - lower)
    old_newlines = [index + 1 for index, byte in enumerate(old_gap) if byte == 0x0A]
    new_newlines = [index + 1 for index, byte in enumerate(new_gap) if byte == 0x0A]
    relative = offset - lower
    if relative not in old_newlines or len(old_newlines) != len(new_newlines):
        return None
    return new_lower + new_newlines[old_newlines.index(relative)]


def map_identifier_range(edit: IdentifierEdit, start: int, end: int) -> tuple[int, int] | None:
    """Carry ``before[start:end]`` across the edit, or ``None`` when it cannot.

    A range that holds tokens keeps exactly those token positions; the bytes
    between the range edges and its outer tokens must be unchanged.  A range
    inside one inter-token gap maps only when that gap is unchanged.
    """

    if not 0 <= start <= end <= len(edit.before):
        return None
    tokens = edit.before_tokens
    inside = [index for index, token in enumerate(tokens) if start <= token[1] and token[2] <= end]
    if any(token[1] < start < token[2] or token[1] < end < token[2] for token in tokens):
        return None  # an edge splits a token
    if inside and not edit.consistent(inside[0], inside[-1] + 1):
        return None
    if not inside:
        mapped_start = map_identifier_seat(edit, start)
        mapped_end = map_identifier_seat(edit, end)
        if mapped_start is None or mapped_end is None:
            return None
        if edit.after[mapped_start:mapped_end] != edit.before[start:end]:
            return None
        return mapped_start, mapped_end
    first, last = inside[0], inside[-1]
    prefix = edit.before[start : tokens[first][1]]
    suffix = edit.before[tokens[last][2] : end]
    after = edit.after_tokens
    new_start = after[first][1] - len(prefix)
    new_end = after[last][2] + len(suffix)
    if first and new_start < after[first - 1][2]:
        return None
    if last + 1 < len(after) and new_end > after[last + 1][1]:
        return None
    if edit.after[new_start : after[first][1]] != prefix:
        return None
    if edit.after[after[last][2] : new_end] != suffix:
        return None
    return new_start, new_end


def _identifiers(tokens: Iterable[_Token]) -> set[str]:
    return {token[0] for token in tokens if _IDENTIFIER.match(token[0]) is not None}


def retired_identifier_renames(
    edits: Iterable[IdentifierEdit],
    surviving_identifiers: frozenset[str],
) -> dict[str, str]:
    """Return the renames saved symbol names may follow.

    ``surviving_identifiers`` holds every identifier of every tracked source
    after the edit.  An identifier qualifies only when no tracked source
    still spells it and every edit respelled it to the same replacement.  A
    C-decorated spelling (``_name``) follows its identifier when no source
    spells the decorated form itself, before or after the edit.
    """

    replacements: dict[str, set[str]] = {}
    spelled_before: set[str] = set()
    for edit in edits:
        spelled_before |= _identifiers(edit.before_tokens)
        for old, new in edit.respellings():
            replacements.setdefault(old, set()).add(new)
    renames: dict[str, str] = {}
    for old, news in sorted(replacements.items()):
        if len(news) != 1 or old in surviving_identifiers:
            continue
        new = next(iter(news))
        renames[old] = new
        decorated = "_" + old
        if decorated not in surviving_identifiers and decorated not in spelled_before:
            renames[decorated] = "_" + new
    return renames


def rename_symbol_text(text: str, renames: Mapping[str, str]) -> str:
    """Respell every renamed identifier that stands alone in ``text``.

    Identifiers are delimited by any non-identifier character, so mangled
    names (``?name@scope@@...``), qualified names (``scope::name``), and
    decorated static locals (``_name$S12``) follow their identifier.  A name
    fused into a longer run (such as a mangled type code) is left alone.
    """

    if not renames:
        return text
    return _IDENTIFIER_RUN.sub(lambda match: renames.get(match.group(0), match.group(0)), text)


__all__ = [
    "IdentifierEdit",
    "identifier_edit",
    "map_identifier_range",
    "map_identifier_seat",
    "rename_symbol_text",
    "retired_identifier_renames",
]
