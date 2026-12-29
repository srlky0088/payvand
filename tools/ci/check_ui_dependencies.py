#!/usr/bin/env python3
"""Reject forbidden application UI/runtime dependencies in the Payvand workspace."""

from __future__ import annotations

import pathlib
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
FORBIDDEN_CARGO = {
    "slint", "slint-build", "tauri", "tauri-build", "wry", "web-view",
    "webview2", "electron", "egui", "eframe", "iced", "makepad",
    "makepad-widgets", "qt", "flutter",
}
FORBIDDEN_GRADLE_MARKERS = (
    "androidx.compose",
    "com.google.android.material",
    "org.jetbrains.kotlin.android",
    "kotlin-stdlib",
    "org.mozilla.geckoview",
)


def dependency_names(table: object) -> set[str]:
    if not isinstance(table, dict):
        return set()
    return {str(name).lower().replace("_", "-") for name in table}


def main() -> int:
    errors: list[str] = []
    for path in sorted(ROOT.rglob("Cargo.toml")):
        if any(part in {"target", ".git"} for part in path.parts):
            continue
        try:
            manifest = tomllib.loads(path.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError) as error:
            errors.append(f"{path.relative_to(ROOT)}: cannot parse manifest: {error}")
            continue

        names: set[str] = set()
        for key in ("dependencies", "dev-dependencies", "build-dependencies"):
            names |= dependency_names(manifest.get(key))
        for target in (manifest.get("target") or {}).values():
            if isinstance(target, dict):
                for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    names |= dependency_names(target.get(key))
        blocked = sorted(names & FORBIDDEN_CARGO)
        if blocked:
            errors.append(f"{path.relative_to(ROOT)}: forbidden Cargo dependencies: {', '.join(blocked)}")

    gradle_files = list(ROOT.glob("apps/payvand-android/**/*.gradle"))
    gradle_files += list(ROOT.glob("apps/payvand-android/**/*.gradle.kts"))
    for path in gradle_files:
        content = path.read_text(encoding="utf-8").lower()
        for marker in FORBIDDEN_GRADLE_MARKERS:
            if marker in content:
                errors.append(f"{path.relative_to(ROOT)}: forbidden Android UI/runtime marker: {marker}")

    manifest = ROOT / "apps/payvand-android/app/src/main/AndroidManifest.xml"
    if manifest.exists() and "android.permission.internet" in manifest.read_text(encoding="utf-8").lower():
        errors.append("Android manifest: INTERNET permission is not allowed in the initial offline-only UI")

    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("UI dependency policy passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
