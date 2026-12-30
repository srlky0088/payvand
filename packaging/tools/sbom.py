#!/usr/bin/env python3
"""Generate a CycloneDX 1.5 SBOM and a license report for one Cargo package.

Input is `cargo metadata --locked --filter-platform <triple>` for the
package's full normal-dependency closure, so the report describes exactly
the crates that were built. Usage:

    cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
      | python3 packaging/tools/sbom.py --root payvand-linux --out-dir DIR --version V
"""
import argparse
import json
import sys
import uuid
from datetime import datetime, timezone


def closure(meta, root_name):
    packages = {p["id"]: p for p in meta["packages"]}
    by_name = {p["name"]: p for p in meta["packages"] if p["name"] == root_name}
    if not by_name:
        sys.exit(f"root package {root_name!r} not found")
    root_id = next(p["id"] for p in meta["packages"] if p["name"] == root_name)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, stack = set(), [root_id]
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            # Keep only normal (runtime) and build-script dependencies for the
            # shipped binary: dev-dependencies never reach the executable.
            kinds = {k.get("kind") for k in dep["dep_kinds"]}
            if kinds & {None, "build"}:
                stack.append(dep["pkg"])
    return [packages[i] for i in sorted(seen)], root_id


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--version", required=True)
    args = ap.parse_args()

    meta = json.load(sys.stdin)
    pkgs, root_id = closure(meta, args.root)
    root_pkg = next(p for p in pkgs if p["id"] == root_id)

    components = []
    for p in pkgs:
        if p["id"] == root_id:
            continue
        source = p.get("source") or "path"
        comp = {
            "type": "library",
            "bom-ref": f"pkg:cargo/{p['name']}@{p['version']}",
            "name": p["name"],
            "version": p["version"],
            "purl": f"pkg:cargo/{p['name']}@{p['version']}",
            "properties": [{"name": "cargo:source", "value": source}],
        }
        if p.get("license"):
            comp["licenses"] = [{"expression": p["license"]}]
        if p.get("repository"):
            comp["externalReferences"] = [{"type": "vcs", "url": p["repository"]}]
        components.append(comp)

    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "component": {
                "type": "application",
                "bom-ref": f"pkg:cargo/{root_pkg['name']}@{args.version}",
                "name": root_pkg["name"],
                "version": args.version,
                "licenses": [{"expression": root_pkg.get("license") or "NOASSERTION"}],
            },
            "tools": [{"name": "packaging/tools/sbom.py", "version": "1"}],
        },
        "components": components,
    }
    with open(f"{args.out_dir}/sbom.cdx.json", "w", encoding="utf-8") as fh:
        json.dump(sbom, fh, indent=2, ensure_ascii=False)
        fh.write("\n")

    rows = sorted(
        (p["name"], p["version"], p.get("license") or "UNKNOWN") for p in pkgs if p["id"] != root_id
    )
    lines = [
        f"# Dependency and license report: {root_pkg['name']} {args.version}",
        "",
        f"Runtime and build-script closure: {len(rows)} crates (locked versions).",
        "GTK 4 and GLib are system libraries and are not listed here; see ldd.txt.",
        "",
        "| Crate | Version | License |",
        "|---|---|---|",
    ]
    lines += [f"| {n} | {v} | {lic} |" for n, v, lic in rows]
    unknown = [n for n, _, lic in rows if lic == "UNKNOWN"]
    lines += ["", f"Crates with no declared license: {len(unknown)}" + (f" ({', '.join(unknown)})" if unknown else "")]
    with open(f"{args.out_dir}/licenses.md", "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    print(f"components={len(components)} unknown_license={len(unknown)}")


if __name__ == "__main__":
    main()
