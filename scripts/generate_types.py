#!/usr/bin/env python3
"""Deterministic schema-driven type generator for Stratyx Python (`_types.py`) and TypeScript (`types.d.ts`).

Reads canonical `schema/*.schema.json` artifacts emitted by `cargo run -p stratyx-codegen`
and generates synchronized static type definitions for Python and TypeScript/WebAssembly.
Pass `--check` in CI to assert zero drift between Rust schemas and generated language bindings.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
SCHEMA_DIR = ROOT / "schema"
PY_TYPES_PATH = ROOT / "bindings" / "python" / "python" / "stratyx" / "_types.py"
TS_TYPES_PATH = ROOT / "bindings" / "wasm" / "types.d.ts"

SCHEMA_FILES = [
    "instrument-spec.schema.json",
    "strategy-spec.schema.json",
    "exec-method.schema.json",
    "order-mandate.schema.json",
    "risk-policy.schema.json",
    "tca-breakdown.schema.json",
    "venue-scorecard.schema.json",
    "cscv-pbo.schema.json",
    "report.schema.json",
    "tearsheet-summary.schema.json",
]


def _pascal_case(snake: str) -> str:
    return "".join(part.capitalize() for part in snake.replace("-", "_").split("_") if part)


def _py_scalar_type(prop: dict[str, Any]) -> str:
    t = prop.get("type")
    if isinstance(t, list):
        non_null = [x for x in t if x != "null"]
        base = _py_scalar_type({"type": non_null[0]}) if non_null else "Any"
        return f"{base} | None"
    if t == "string":
        if "const" in prop:
            return f'Literal["{prop["const"]}"]'
        if "enum" in prop:
            vals = ", ".join(f'"{v}"' for v in prop["enum"])
            return f"Literal[{vals}]"
        return "str"
    if t == "integer":
        return "int"
    if t == "number":
        return "float"
    if t == "boolean":
        return "bool"
    if t == "array":
        item_t = _py_scalar_type(prop.get("items", {}))
        return f"list[{item_t}]"
    return "Any"


def _ts_scalar_type(prop: dict[str, Any]) -> str:
    t = prop.get("type")
    if isinstance(t, list):
        non_null = [x for x in t if x != "null"]
        base = _ts_scalar_type({"type": non_null[0]}) if non_null else "unknown"
        return f"{base} | null"
    if t == "string":
        if "const" in prop:
            return f'"{prop["const"]}"'
        if "enum" in prop:
            return " | ".join(f'"{v}"' for v in prop["enum"])
        return "string"
    if t in ("integer", "number"):
        return "number"
    if t == "boolean":
        return "boolean"
    if t == "array":
        item_t = _ts_scalar_type(prop.get("items", {}))
        return f"Array<{item_t}>"
    return "unknown"


def _load_schemas() -> dict[str, dict[str, Any]]:
    loaded: dict[str, dict[str, Any]] = {}
    for filename in SCHEMA_FILES:
        path = SCHEMA_DIR / filename
        if not path.exists():
            raise FileNotFoundError(
                f"Missing schema {path}; run `cargo run -p stratyx-codegen` first."
            )
        loaded[filename] = json.loads(path.read_text(encoding="utf-8"))
    return loaded


def _emit_tagged_union_py(union_name: str, schema: dict[str, Any]) -> list[str]:
    lines: list[str] = []
    variants = schema.get("oneOf") or schema.get("anyOf") or []
    variant_names: list[str] = []
    for variant in variants:
        props: dict[str, Any] = variant.get("properties", {})
        tag_const = props.get("type", {}).get("const")
        if not tag_const:
            continue
        cls_name = f"{union_name}{_pascal_case(tag_const)}"
        variant_names.append(cls_name)
        lines.append(f"class {cls_name}(TypedDict):")
        for key, p_schema in props.items():
            py_t = f'Literal["{tag_const}"]' if key == "type" else _py_scalar_type(p_schema)
            lines.append(f"    {key}: {py_t}")
        lines.append("")
    if variant_names:
        lines.append(f"{union_name}: TypeAlias = " + " | ".join(variant_names))
        lines.append("")
    return lines


def _emit_object_py(cls_name: str, schema: dict[str, Any]) -> list[str]:
    props: dict[str, Any] = schema.get("properties", {})
    lines = [f"class {cls_name}(TypedDict):"]
    if not props:
        lines.append("    pass")
    else:
        for key, p_schema in props.items():
            lines.append(f"    {key}: {_py_scalar_type(p_schema)}")
    lines.append("")
    return lines


def _emit_tagged_union_ts(union_name: str, schema: dict[str, Any]) -> list[str]:
    lines: list[str] = []
    variants = schema.get("oneOf") or schema.get("anyOf") or []
    variant_names: list[str] = []
    for variant in variants:
        props: dict[str, Any] = variant.get("properties", {})
        tag_const = props.get("type", {}).get("const")
        if not tag_const:
            continue
        iface_name = f"{union_name}{_pascal_case(tag_const)}"
        variant_names.append(iface_name)
        lines.append(f"export interface {iface_name} {{")
        for key, p_schema in props.items():
            ts_t = f'"{tag_const}"' if key == "type" else _ts_scalar_type(p_schema)
            lines.append(f"  {key}: {ts_t};")
        lines.append("}")
        lines.append("")
    if variant_names:
        lines.append(f"export type {union_name} = " + " | ".join(variant_names) + ";")
        lines.append("")
    return lines


def _emit_object_ts(iface_name: str, schema: dict[str, Any]) -> list[str]:
    props: dict[str, Any] = schema.get("properties", {})
    lines = [f"export interface {iface_name} {{"]
    for key, p_schema in props.items():
        lines.append(f"  {key}: {_ts_scalar_type(p_schema)};")
    lines.append("}")
    lines.append("")
    return lines


def render_python_types(schemas: dict[str, dict[str, Any]]) -> str:
    lines = [
        '"""Auto-generated Stratyx TypedDict and Literal definitions from `schema/*.schema.json`.',
        "",
        "DO NOT EDIT MANUALLY — regenerate via `python3 scripts/generate_types.py`.",
        '"""',
        "",
        "from __future__ import annotations",
        "",
        "from typing import Any, Literal, TypeAlias, TypedDict",
        "",
        "",
        "class ValidationIssueDict(TypedDict):",
        "    path: str",
        "    message: str",
        "",
    ]
    lines.extend(_emit_tagged_union_py("StrategySpecDict", schemas["strategy-spec.schema.json"]))
    lines.extend(_emit_tagged_union_py("ExecMethodDict", schemas["exec-method.schema.json"]))
    lines.extend(_emit_object_py("OrderMandateDict", schemas["order-mandate.schema.json"]))
    lines.extend(_emit_object_py("RiskPolicyDict", schemas["risk-policy.schema.json"]))
    lines.extend(_emit_object_py("TcaBreakdownDict", schemas["tca-breakdown.schema.json"]))
    lines.extend(_emit_object_py("VenueScorecardDict", schemas["venue-scorecard.schema.json"]))
    lines.extend(_emit_object_py("CscvPboDict", schemas["cscv-pbo.schema.json"]))
    return "\n".join(lines).rstrip() + "\n"


def render_typescript_types(schemas: dict[str, dict[str, Any]]) -> str:
    lines = [
        "// Auto-generated Stratyx TypeScript interfaces from `schema/*.schema.json`.",
        "// DO NOT EDIT MANUALLY — regenerate via `python3 scripts/generate_types.py`.",
        "",
        "export interface ValidationIssue {",
        "  path: string;",
        "  message: string;",
        "}",
        "",
    ]
    lines.extend(_emit_tagged_union_ts("StrategySpec", schemas["strategy-spec.schema.json"]))
    lines.extend(_emit_tagged_union_ts("ExecMethod", schemas["exec-method.schema.json"]))
    lines.extend(_emit_object_ts("OrderMandate", schemas["order-mandate.schema.json"]))
    lines.extend(_emit_object_ts("RiskPolicy", schemas["risk-policy.schema.json"]))
    lines.extend(
        _emit_object_ts(
            "ImplementationShortfallBreakdown",
            schemas["tca-breakdown.schema.json"],
        )
    )
    lines.extend(_emit_object_ts("VenueScorecard", schemas["venue-scorecard.schema.json"]))
    lines.extend(_emit_object_ts("CscvPboResult", schemas["cscv-pbo.schema.json"]))
    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify generated files match schemas without writing to disk.",
    )
    args = parser.parse_args()

    schemas = _load_schemas()
    py_content = render_python_types(schemas)
    ts_content = render_typescript_types(schemas)

    if args.check:
        ok = True
        if not PY_TYPES_PATH.exists() or PY_TYPES_PATH.read_text(encoding="utf-8") != py_content:
            sys.stderr.write(f"Drift detected in {PY_TYPES_PATH}\n")
            ok = False
        if not TS_TYPES_PATH.exists() or TS_TYPES_PATH.read_text(encoding="utf-8") != ts_content:
            sys.stderr.write(f"Drift detected in {TS_TYPES_PATH}\n")
            ok = False
        return 0 if ok else 1

    PY_TYPES_PATH.parent.mkdir(parents=True, exist_ok=True)
    TS_TYPES_PATH.parent.mkdir(parents=True, exist_ok=True)
    PY_TYPES_PATH.write_text(py_content, encoding="utf-8")
    TS_TYPES_PATH.write_text(ts_content, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
