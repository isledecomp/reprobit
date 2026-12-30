"""Plan and publish reviewed source-derived authority regeneration.

``rbit source lock`` refuses to bless stale pins.  This module captures one
immutable project snapshot, delegates the closed classic derivations to
``reprobit.classic_source_regeneration``, and returns a reviewable plan whose
publication is guarded by compare-and-swap preconditions.

The derivation only refreshes mechanical identities.  It never deletes an
unknown record or bypasses a validator, and the result must still pass source
locking and a from-scratch byte verification before it can be certified.
"""

from __future__ import annotations

import os
import re
import subprocess
from collections.abc import Mapping
from dataclasses import dataclass, field
from hashlib import sha256
from pathlib import Path, PurePosixPath
from types import MappingProxyType
from typing import Any

from reprobit.authority_snapshot import AuthoritySnapshotError, json_authority_members
from reprobit.classic.identifier_renames import (
    IdentifierEdit,
    identifier_edit,
    retired_identifier_renames,
)
from reprobit.classic_source_regeneration import derive_classic_source_regeneration
from reprobit.process import NO_WINDOW_CREATION_FLAGS
from reprobit.project_loader import load_project
from reprobit.schema import (
    BuildPlanDocument,
    InterventionDocument,
    ProjectSpec,
    ProofDocument,
    SourceManifestDocument,
)
from reprobit.source_lock import SourceLockError, receipt_source_input
from reprobit.strict_json import canonical_json, strict_loads
from reprobit.transactions import CASTransaction, TransactionResult

PREIMAGE_HISTORY_DEPTH = 64
_IDENTIFIER_SOURCE_SUFFIXES = frozenset(
    {".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inc", ".inl"}
)


class SourceRegenerationError(ValueError):
    """Regeneration cannot propose a provable replacement for a stale pin."""


@dataclass(frozen=True, slots=True)
class RegenerationChange:
    """One recorded field replacement inside one committed document."""

    document: str
    location: str
    before: str
    after: str


@dataclass(frozen=True, slots=True)
class RegenerationPlan:
    """A reviewed set of document rewrites plus the exact bytes they assume."""

    changes: tuple[RegenerationChange, ...]
    documents: Mapping[str, bytes]
    document_preimages: Mapping[str, str]
    control_preimages: Mapping[str, str | None]
    authority_directories: Mapping[str, tuple[str, ...]]
    read_sources: Mapping[str, str]
    identifier_renames: Mapping[str, str] = field(default_factory=lambda: MappingProxyType({}))
    """Identifiers the source edits retired, with their one replacement."""

    @property
    def changed_documents(self) -> tuple[str, ...]:
        return tuple(sorted({change.document for change in self.changes}))


class ProjectSourceReader:
    """Read project-relative source files once, remembering the exact bytes."""

    def __init__(self, root: Path, *, clean_preimage_root: Path | None = None) -> None:
        self._root = root
        self._clean_preimage_root = clean_preimage_root or root
        self._cache: dict[str, bytes] = {}
        self._digests: dict[str, str] = {}

    def read(self, relative: str, *, wanted_by: str) -> bytes:
        cached = self._cache.get(relative)
        if cached is not None:
            return cached
        try:
            _size, digest, data = receipt_source_input(self._root, relative, capture=True)
        except SourceLockError as exc:
            raise SourceRegenerationError(f"{wanted_by} cannot read {relative!r}: {exc}") from exc
        assert data is not None
        self._cache[relative] = data
        self._digests[relative] = digest.value
        return data

    def _git(self, *arguments: str) -> bytes | None:
        try:
            completed = subprocess.run(
                ("git", "-C", os.fspath(self._clean_preimage_root), *arguments),
                check=False,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                creationflags=NO_WINDOW_CREATION_FLAGS,
            )
        except OSError:
            return None
        return None if completed.returncode else completed.stdout

    def read_clean_preimage(self, relative: str, *, expected_sha256: str) -> bytes | None:
        """Return the matching clean bytes of ``relative`` from the preimage root.

        The clean preimage root is either the project itself, whose committed
        blob at Git HEAD is the clean input, or an exact copy of the committed
        tree that may carry no Git metadata at all.  When the edit is already
        committed, the recorded bytes are an earlier version of the file, so
        the file's own history is searched too, newest first and at most
        ``PREIMAGE_HISTORY_DEPTH`` versions deep.  A candidate counts only
        when its digest is the recorded one.
        """

        candidate = self._clean_preimage_root / relative
        try:
            data = candidate.read_bytes()
        except OSError:
            data = None
        if data is not None and sha256(data).hexdigest() == expected_sha256:
            return data
        head = self._git("cat-file", "blob", f"HEAD:./{relative}")
        if head is not None and sha256(head).hexdigest() == expected_sha256:
            return head
        revisions = self._git(
            "rev-list", f"--max-count={PREIMAGE_HISTORY_DEPTH}", "HEAD", "--", f"./{relative}"
        )
        for revision in (revisions or b"").decode("ascii", "replace").split():
            blob = self._git("cat-file", "blob", f"{revision}:./{relative}")
            if blob is not None and sha256(blob).hexdigest() == expected_sha256:
                return blob
        return None

    @property
    def digests(self) -> dict[str, str]:
        return dict(self._digests)


def _authority_members(root: Path, relative: str) -> tuple[str, ...]:
    try:
        members = json_authority_members(root, relative)
    except AuthoritySnapshotError as exc:
        raise SourceRegenerationError(
            f"cannot inspect source-regeneration authority {relative!r}: {exc}"
        ) from exc
    directory = root.joinpath(*PurePosixPath(relative).parts)
    if not directory.is_dir():
        raise SourceRegenerationError(
            f"source-regeneration authority directory is unavailable: {relative!r}"
        )
    return members


def _read_project_file(root: Path, relative: str, *, wanted_by: str) -> tuple[bytes, str]:
    try:
        _size, digest, data = receipt_source_input(root, relative, capture=True)
    except SourceLockError as exc:
        raise SourceRegenerationError(f"{wanted_by} cannot read {relative!r}: {exc}") from exc
    assert data is not None
    return data, digest.value


def _read_json_document(
    root: Path,
    relative: str,
    model: type[BuildPlanDocument] | type[InterventionDocument] | type[ProofDocument],
) -> tuple[Any, str]:
    data, digest = _read_project_file(
        root,
        relative,
        wanted_by="source regeneration",
    )
    try:
        value = strict_loads(data)
    except ValueError as exc:
        raise SourceRegenerationError(
            f"source-regeneration authority {relative!r} is invalid: {exc}"
        ) from exc
    _validate_json_document(relative, value, model)
    return value, digest


def _validate_json_document(
    relative: str,
    value: Any,
    model: type[BuildPlanDocument] | type[InterventionDocument] | type[ProofDocument],
) -> None:
    try:
        model.model_validate_json(canonical_json(value))
    except ValueError as exc:
        raise SourceRegenerationError(
            f"source-regeneration authority {relative!r} is invalid: {exc}"
        ) from exc


def _identifier_renames(
    root: Path,
    spec: ProjectSpec,
    reader: ProjectSourceReader,
) -> tuple[dict[str, IdentifierEdit], dict[str, str]]:
    """Find identifier-only edits since the locked sources and their renames.

    The source manifest still records the clean digests the saved guidance
    was derived from.  Every tracked C/C++ source whose bytes moved and whose
    clean preimage is available is compared with it; edits that only respell
    identifiers are returned with the renames they retired from every tracked
    source (a survivor is searched as a plain spelling, so a mention in a
    comment or string literal also keeps an identifier from being renamed).
    """

    manifest_path = root / spec.layout.source_manifest
    try:
        manifest = SourceManifestDocument.model_validate_json(manifest_path.read_bytes())
    except (OSError, ValueError):
        return {}, {}
    sources: dict[str, bytes] = {}
    edits: dict[str, IdentifierEdit] = {}
    for entry in manifest.entries:
        if PurePosixPath(entry.path).suffix.casefold() not in _IDENTIFIER_SOURCE_SUFFIXES:
            continue
        try:
            _size, digest, data = receipt_source_input(root, entry.path, capture=True)
        except SourceLockError:
            continue
        assert data is not None
        sources[entry.path] = data
        if digest.value == entry.digest.value:
            continue
        preimage = reader.read_clean_preimage(entry.path, expected_sha256=entry.digest.value)
        if preimage is None:
            continue
        edit = identifier_edit(preimage, reader.read(entry.path, wanted_by="rename following"))
        if edit is not None and edit.respellings():
            edits[entry.path] = edit
    if not edits:
        return {}, {}
    candidates = {old for edit in edits.values() for old, _new in edit.respellings()}
    spellings = sorted({*candidates, *("_" + old for old in candidates)}, key=len, reverse=True)
    pattern = re.compile(
        rb"(?<![A-Za-z0-9_])("
        + b"|".join(re.escape(item.encode("ascii")) for item in spellings)
        + rb")(?![A-Za-z0-9_])"
    )
    surviving = {
        match.group(1).decode("ascii")
        for data in sources.values()
        for match in pattern.finditer(data)
    }
    return edits, retired_identifier_renames(edits.values(), frozenset(surviving))


def plan_source_regeneration(
    project_root: Path | str,
    *,
    clean_preimage_root: Path | str | None = None,
) -> RegenerationPlan:
    """Propose pin regenerations for every stale mechanical derivation."""

    root = Path(project_root).resolve(strict=True)
    config_relative = "reprobit.toml"
    config_data, config_digest = _read_project_file(
        root,
        config_relative,
        wanted_by="source regeneration",
    )
    spec = load_project(root)
    if (
        _read_project_file(
            root,
            config_relative,
            wanted_by="source regeneration",
        )[0]
        != config_data
    ):
        raise SourceRegenerationError("reprobit.toml changed while regeneration was planned")

    intervention_members = _authority_members(root, spec.layout.interventions)
    proof_members = _authority_members(root, spec.layout.proofs)
    authority_directories = {
        spec.layout.interventions: intervention_members,
        spec.layout.proofs: proof_members,
    }
    documents: dict[str, Any] = {}
    document_models: dict[
        str,
        type[BuildPlanDocument] | type[InterventionDocument] | type[ProofDocument],
    ] = {}
    document_preimages: dict[str, str] = {}
    control_preimages: dict[str, str | None] = {config_relative: config_digest}
    for directory, members, model in (
        (spec.layout.interventions, intervention_members, InterventionDocument),
        (spec.layout.proofs, proof_members, ProofDocument),
    ):
        for member in members:
            name = (PurePosixPath(directory) / member).as_posix()
            documents[name], document_preimages[name] = _read_json_document(
                root,
                name,
                model,
            )
            document_models[name] = model

    plan_relative = spec.layout.build_plan
    plan_path = root / plan_relative
    if os.path.lexists(plan_path):
        documents[plan_relative], document_preimages[plan_relative] = _read_json_document(
            root,
            plan_relative,
            BuildPlanDocument,
        )
        document_models[plan_relative] = BuildPlanDocument
    else:
        control_preimages[plan_relative] = None

    preimage_root = (
        Path(clean_preimage_root).resolve(strict=True) if clean_preimage_root is not None else root
    )
    reader = ProjectSourceReader(root, clean_preimage_root=preimage_root)
    identifier_edits, identifier_renames = _identifier_renames(root, spec, reader)
    derived = derive_classic_source_regeneration(
        documents=documents,
        plan_relative=plan_relative,
        reader=reader,
        error_type=SourceRegenerationError,
        identifier_edits=identifier_edits,
        identifier_renames=identifier_renames,
    )
    for name in derived.updated_documents:
        _validate_json_document(name, documents[name], document_models[name])
    for relative, expected_members in authority_directories.items():
        if _authority_members(root, relative) != expected_members:
            raise SourceRegenerationError(
                f"source-regeneration authority membership changed: {relative!r}"
            )
    changes = tuple(
        RegenerationChange(change.document, change.location, change.before, change.after)
        for change in derived.changes
    )
    return RegenerationPlan(
        changes=changes,
        documents=MappingProxyType(
            {name: canonical_json(documents[name]) for name in derived.updated_documents}
        ),
        document_preimages=MappingProxyType(dict(document_preimages)),
        control_preimages=MappingProxyType(control_preimages),
        authority_directories=MappingProxyType(authority_directories),
        read_sources=MappingProxyType(reader.digests),
        identifier_renames=MappingProxyType(dict(identifier_renames)),
    )


def apply_source_regeneration(
    project_root: Path | str,
    plan: RegenerationPlan,
) -> TransactionResult | None:
    """Write a regeneration plan transactionally against the bytes it read."""

    if not plan.changes:
        return None
    root = Path(project_root).resolve(strict=True)
    transaction = CASTransaction(root)
    for name in plan.changed_documents:
        transaction.write(
            name,
            plan.documents[name],
            expected_sha256=plan.document_preimages[name],
        )
    for name, digest in sorted(plan.document_preimages.items()):
        if name not in plan.documents:
            transaction.assert_unchanged(name, expected_sha256=digest)
    for name, control_digest in sorted(plan.control_preimages.items()):
        transaction.assert_unchanged(name, expected_sha256=control_digest)
    for relative, members in sorted(plan.authority_directories.items()):
        transaction.assert_json_members(relative, expected_members=members)
    for path, source_digest in sorted(plan.read_sources.items()):
        transaction.assert_unchanged(path, expected_sha256=source_digest)
    return transaction.commit()


__all__ = [
    "ProjectSourceReader",
    "RegenerationChange",
    "RegenerationPlan",
    "SourceRegenerationError",
    "apply_source_regeneration",
    "plan_source_regeneration",
]
