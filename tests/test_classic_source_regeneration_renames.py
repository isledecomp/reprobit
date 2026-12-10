"""Regeneration follows identifier-only source edits into saved records."""

from __future__ import annotations

import subprocess
from bisect import bisect_left
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast

from reprobit.artifacts import digest_bytes
from reprobit.classic.identifier_renames import identifier_edit
from reprobit.classic.overlay_document import render_classic_overlay_proposal
from reprobit.classic.overlay_tokens import _build_token_index, _seat_digest_from_index, _seat_lines
from reprobit.classic_source_regeneration import derive_classic_source_regeneration
from reprobit.schema import ProjectSpec
from reprobit.source_regeneration import ProjectSourceReader, _identifier_renames

PATH = "src/widget.cpp"
BEFORE = b"int Widget::FUN_1000(int p_unk0x08)\n{\n\treturn p_unk0x08 + 1;\n}\n\nint omega;\n"
AFTER = b"int Widget::Compute(int p_value)\n{\n\treturn p_value + 1;\n}\n\nint omega;\n"
OLD_SYMBOL = "?FUN_1000@Widget@@QAEHH@Z"
NEW_SYMBOL = "?Compute@Widget@@QAEHH@Z"
OTHER_SYMBOL = "?Beta@Widget@@QAEHXZ"


class _Reader:
    def __init__(self, files: dict[str, bytes], preimages: dict[str, bytes]) -> None:
        self._files = files
        self._preimages = preimages

    def read(self, relative: str, *, wanted_by: str) -> bytes:
        return self._files[relative]

    def read_clean_preimage(self, relative: str, *, expected_sha256: str) -> bytes | None:
        data = self._preimages.get(relative)
        return data if data is not None and digest_bytes(data) == expected_sha256 else None


def _newline_anchor(source: bytes, offset: int) -> dict[str, Any]:
    index = _build_token_index(source)
    boundary = bisect_left(index.source_starts, offset)
    line_before, line_after = _seat_lines(source, offset)
    return {
        "ctx": _seat_digest_from_index(index, boundary, 3, 3),
        "b": 3,
        "a": 3,
        "line_before": digest_bytes(line_before),
        "line_after": digest_bytes(line_after),
    }


def _body(source: bytes) -> bytes:
    return source[source.index(b"{") : source.index(b"}") + 1]


def _documents() -> dict[str, Any]:
    operation = {
        "id": "op_body",
        "op": "insert",
        "anchor": _newline_anchor(BEFORE, BEFORE.index(b"\treturn")),
        "gen": {"k": "fwd", "id": "Spare"},
    }
    declaration = {
        "path": PATH,
        "clean": digest_bytes(BEFORE),
        "effective": "0" * 64,
        "ops": [operation],
    }
    rendered = render_classic_overlay_proposal([declaration], {PATH: BEFORE}).outputs[PATH]
    output = {
        "path": PATH,
        "clean": digest_bytes(BEFORE),
        "effective": digest_bytes(rendered),
        "size": len(rendered),
        "ops": [operation],
    }
    claim = {
        "bindings": [],
        "function": "Widget::FUN_1000",
        "kind": "function_scope",
        "leaf": 0,
        "operation": "op_body",
        "range_sha256": digest_bytes(_body(BEFORE)),
        "range_size": len(_body(BEFORE)),
    }
    return {
        "reprobit/interventions/unit.json": {
            "source": PATH,
            "interventions": [
                {
                    "id": "fn_unit",
                    "family": "equal_body_strict",
                    "scope": {"function": OLD_SYMBOL, "translation_unit": "tu_unit"},
                    "symbol": OLD_SYMBOL,
                    "beneficiaries": [
                        {"function": OLD_SYMBOL, "target": "t", "translation_unit": "tu_unit"},
                        {"function": OTHER_SYMBOL, "target": "t", "translation_unit": "tu_unit"},
                    ],
                    "parameters": [],
                },
                {
                    "id": "project_overlay",
                    "family": "source_overlay_graph",
                    "parameters": [
                        {"name": "outputs", "value": [output]},
                        {"name": "semantic_claims", "value": {"bindings": [claim]}},
                    ],
                },
            ],
        },
        "reprobit/proofs/unit.json": {
            "expected_observations": [
                {
                    "intervention_id": "fn_unit",
                    "expected_values": {"retail_relocations": [{"target": OLD_SYMBOL}]},
                }
            ]
        },
        "reprobit/build-plan.json": {
            "translation_units": [
                {
                    "id": "tu_unit",
                    "source": PATH,
                    "group_order": {"orders": [[OLD_SYMBOL, OTHER_SYMBOL]]},
                }
            ]
        },
    }


def _derive(documents: dict[str, Any], after: bytes) -> Any:
    edit = identifier_edit(BEFORE, after)
    assert edit is not None
    return derive_classic_source_regeneration(
        documents=documents,
        plan_relative="reprobit/build-plan.json",
        reader=_Reader({PATH: after}, {PATH: BEFORE}),
        error_type=ValueError,
        identifier_edits={PATH: edit},
        identifier_renames={"FUN_1000": "Compute", "_FUN_1000": "_Compute"},
    )


def test_saved_symbol_names_follow_a_retired_identifier() -> None:
    documents = _documents()
    result = _derive(documents, AFTER)

    unit = documents["reprobit/interventions/unit.json"]["interventions"][0]
    assert unit["scope"]["function"] == NEW_SYMBOL
    assert unit["symbol"] == NEW_SYMBOL
    # Beneficiaries keep their canonical order under the new name.
    assert [item["function"] for item in unit["beneficiaries"]] == [OTHER_SYMBOL, NEW_SYMBOL]
    proof = documents["reprobit/proofs/unit.json"]["expected_observations"][0]
    assert proof["expected_values"]["retail_relocations"] == [{"target": NEW_SYMBOL}]
    plan = documents["reprobit/build-plan.json"]["translation_units"][0]
    assert plan["group_order"]["orders"] == [[NEW_SYMBOL, OTHER_SYMBOL]]
    assert set(result.updated_documents) == set(documents)


def test_a_renamed_function_claim_and_its_overlay_follow_the_edit() -> None:
    documents = _documents()
    _derive(documents, AFTER)

    overlay = documents["reprobit/interventions/unit.json"]["interventions"][1]
    values = {item["name"]: item["value"] for item in overlay["parameters"]}
    claim = values["semantic_claims"]["bindings"][0]
    assert claim["function"] == "Widget::Compute"
    assert claim["range_sha256"] == digest_bytes(_body(AFTER))
    assert claim["range_size"] == len(_body(AFTER))
    output = values["outputs"][0]
    assert output["clean"] == digest_bytes(AFTER)
    rendered = render_classic_overlay_proposal([output], {PATH: AFTER}).outputs[PATH]
    assert digest_bytes(rendered) == output["effective"]
    assert rendered.index(b"{") < rendered.index(b"class Spare;") < rendered.index(b"\treturn")


def test_a_claim_whose_body_is_not_a_consistent_rename_keeps_its_pin() -> None:
    from reprobit.classic_source_regeneration import (
        _ClassicRegenerationContext,
        _restate_renamed_claims,
    )

    before = b"int Widget::FUN_1000(int p_unk0x08)\n{\n\treturn p_unk0x08 + p_unk0x08;\n}\n"
    partial = b"int Widget::Compute(int p_value)\n{\n\treturn p_value + p_unk0x08;\n}\n"
    consistent = b"int Widget::Compute(int p_value)\n{\n\treturn p_value + p_value;\n}\n"
    results = {}
    for name, after in (("partial", partial), ("consistent", consistent)):
        edit = identifier_edit(before, after)
        assert edit is not None
        claim = {
            "bindings": [],
            "function": "Widget::FUN_1000",
            "kind": "function_scope",
            "leaf": 0,
            "operation": f"{PATH}#0",
            "range_sha256": digest_bytes(_body(before)),
            "range_size": len(_body(before)),
        }
        overlay = {
            "id": "project_overlay",
            "family": "source_overlay_graph",
            "parameters": [{"name": "semantic_claims", "value": {"bindings": [claim]}}],
        }
        context = _ClassicRegenerationContext(
            documents={"doc": {"interventions": [overlay]}},
            plan_relative="reprobit/build-plan.json",
            reader=_Reader({PATH: after}, {PATH: before}),
            error_type=ValueError,
            identifier_edits={PATH: edit},
            identifier_renames={"FUN_1000": "Compute"},
        )
        _restate_renamed_claims(context)
        results[name] = claim["range_sha256"]

    assert results["partial"] == digest_bytes(_body(before))
    assert results["consistent"] == digest_bytes(_body(consistent))


def _git(root: Path, *arguments: str) -> None:
    subprocess.run(
        (
            "git",
            "-c",
            "user.name=ReproBit tests",
            "-c",
            "user.email=reprobit@example.invalid",
            *arguments,
        ),
        cwd=root,
        check=True,
        capture_output=True,
    )


def _manifest(entries: dict[str, bytes]) -> bytes:
    from reprobit.strict_json import canonical_json

    return canonical_json(
        {
            "algorithm": "portable-source-v1",
            "complete": True,
            "schema_version": 3,
            "selection": sorted(entries),
            "entries": [
                {
                    "digest": {"algorithm": "sha256", "value": digest_bytes(data)},
                    "path": path,
                    "size": len(data),
                }
                for path, data in sorted(entries.items())
            ],
        }
    )


def test_committed_renames_are_found_from_the_manifest_and_file_history(tmp_path: Path) -> None:
    other = b"int Widget::Beta()\n{\n\treturn m_shared; // keeps FUN_keep alive\n}\n"
    edited_other = other
    sources = {PATH: BEFORE, "src/other.cpp": other}
    for relative, data in sources.items():
        (tmp_path / relative).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / relative).write_bytes(data)
    manifest = tmp_path / "reprobit" / "source-manifest.json"
    manifest.parent.mkdir()
    manifest.write_bytes(_manifest(sources))
    _git(tmp_path, "init", "-q")
    _git(tmp_path, "add", ".")
    _git(tmp_path, "commit", "-qm", "clean")
    (tmp_path / PATH).write_bytes(AFTER)
    (tmp_path / "src/other.cpp").write_bytes(edited_other)
    _git(tmp_path, "commit", "-qam", "rename")

    spec = cast(
        ProjectSpec,
        SimpleNamespace(
            layout=SimpleNamespace(source_manifest=str(manifest.relative_to(tmp_path)))
        ),
    )
    reader = ProjectSourceReader(tmp_path)
    edits, renames = _identifier_renames(tmp_path, spec, reader)

    assert set(edits) == {PATH}
    assert renames == {
        "FUN_1000": "Compute",
        "_FUN_1000": "_Compute",
        "p_unk0x08": "p_value",
        "_p_unk0x08": "_p_value",
    }
    # The committed edit hides the clean bytes from HEAD; history still has them.
    assert reader.read_clean_preimage(PATH, expected_sha256=digest_bytes(BEFORE)) == BEFORE


def test_an_identifier_another_source_still_spells_is_not_renamed(tmp_path: Path) -> None:
    other = b"int Widget::Beta()\n{\n\treturn FUN_1000(1);\n}\n"
    sources = {PATH: BEFORE, "src/other.cpp": other}
    for relative, data in sources.items():
        (tmp_path / relative).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / relative).write_bytes(data)
    manifest = tmp_path / "reprobit" / "source-manifest.json"
    manifest.parent.mkdir()
    manifest.write_bytes(_manifest(sources))
    _git(tmp_path, "init", "-q")
    _git(tmp_path, "add", ".")
    _git(tmp_path, "commit", "-qm", "clean")
    (tmp_path / PATH).write_bytes(AFTER)

    spec = cast(
        ProjectSpec,
        SimpleNamespace(layout=SimpleNamespace(source_manifest="reprobit/source-manifest.json")),
    )
    edits, renames = _identifier_renames(tmp_path, spec, ProjectSourceReader(tmp_path))

    assert set(edits) == {PATH}
    assert "FUN_1000" not in renames
    assert renames["p_unk0x08"] == "p_value"


def _pin(data: bytes) -> dict[str, Any]:
    from reprobit.classic.source_proofs import source_overlay_significant_sha256

    return {
        "baseline_sha256": digest_bytes(data),
        "baseline_size": len(data),
        "baseline_line_count": data.count(b"\n"),
        "baseline_significant_token_sha256": source_overlay_significant_sha256(data),
    }


def test_a_witness_range_pin_follows_an_identifier_edit_when_its_range_is_unique() -> None:
    from reprobit.classic_source_regeneration import (
        _ClassicRegenerationContext,
        _restate_renamed_range_pins,
    )

    before = (
        b"struct Entry {\n\tEntry(Widget* p) : m_name(p->GetUnknown48()) {}\n};\n"
        b"int pad;\nint pad;\n"
    )
    after = (
        b"struct Entry {\n\tEntry(Widget* p) : m_name(p->GetName()) {}\n};\nint pad;\nint pad;\n"
    )
    edit = identifier_edit(before, after)
    assert edit is not None
    unique = before[: before.index(b"};") + 3]
    repeated = b"int pad;\n"
    witness = {"path": PATH, "class_body_range_pin": _pin(unique), "pad_pin": _pin(repeated)}
    context = _ClassicRegenerationContext(
        documents={},
        plan_relative="reprobit/build-plan.json",
        reader=_Reader({PATH: after}, {PATH: before}),
        error_type=ValueError,
    )

    _restate_renamed_range_pins(context, witness, edit, document_name="doc", location="witness")

    assert witness["class_body_range_pin"] == _pin(after[: after.index(b"};") + 3])
    # The repeated range is not unique in the preimage, so it is left alone.
    assert witness["pad_pin"] == _pin(repeated)
