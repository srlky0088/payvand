#!/usr/bin/env python3
"""Generate a small CycloneDX 1.5 SBOM from Cargo metadata using only Python stdlib."""

from __future__ import annotations

import argparse
import json
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--metadata", required=True, type=Path)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--commit", default="unknown")
    args = parser.parse_args()

    metadata: dict[str, Any] = json.loads(args.metadata.read_text(encoding="utf-8"))
    packages = metadata.get("packages") or []
    components: list[dict[str, Any]] = []
    package_refs: dict[str, str] = {}

    for package in packages:
        name = str(package["name"])
        version = str(package["version"])
        source = package.get("source")
        bom_ref = f"pkg:cargo/{name}@{version}"
        package_refs[str(package["id"])] = bom_ref
        component: dict[str, Any] = {
            "type": "library" if source else "application",
            "bom-ref": bom_ref,
            "name": name,
            "version": version,
            "scope": "required",
        }
        license_value = package.get("license")
        if license_value:
            component["licenses"] = [{"license": {"expression": license_value}}]
        if source:
            component["properties"] = [{"name": "cargo.source", "value": source}]
        components.append(component)

    if args.platform == "linux":
        components.append(
            {
                "type": "library",
                "bom-ref": "system:gtk4",
                "name": "GTK 4 (operating-system runtime dependency)",
                "version": "provided by target distribution",
                "scope": "required",
                "licenses": [{"license": {"expression": "LGPL-2.1-or-later"}}],
            }
        )

    dependencies: list[dict[str, Any]] = []
    resolve = metadata.get("resolve") or {}
    for node in resolve.get("nodes") or []:
        ref = package_refs.get(node.get("id", ""))
        if not ref:
            continue
        depends_on = sorted(
            {
                package_refs[dependency.get("pkg", "")]
                for dependency in node.get("deps") or []
                if dependency.get("pkg", "") in package_refs
            }
        )
        dependencies.append({"ref": ref, "dependsOn": depends_on})

    document = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
            "component": {
                "type": "application",
                "name": "Payvand",
                "version": "1.0.3",
                "properties": [
                    {"name": "payvand.platform", "value": args.platform},
                    {"name": "payvand.source-commit", "value": args.commit},
                    {"name": "payvand.gui-stage", "value": "G0 feasibility"},
                ],
            },
        },
        "components": sorted(components, key=lambda item: (item["name"], item["version"])),
        "dependencies": sorted(dependencies, key=lambda item: item["ref"]),
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        json.dumps(document, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
