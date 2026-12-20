#!/usr/bin/env python3
"""Check that this workspace keeps the proprietary license and has not slipped back to MIT.

    python scripts/license_policy.py            # prints problems, exit 1 if any

Checked:
  - LICENSE exists, is the DummVinci Proprietary License, contains its key clauses, and has no MIT text;
  - Cargo.toml [workspace.package] uses `license-file = "LICENSE"` and no SPDX `license = ...`;
  - every crates/*/Cargo.toml inherits it with `license-file.workspace = true`.

Changing the license away from this one needs a decision by dummJo; do not "fix" this check to allow MIT.
Standard library only.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

TITLE = "DummVinci Proprietary License (Written Permission Required)"
# (what, phrase) pairs; phrases are matched case-insensitively against LICENSE.
KEY_CLAUSES = [
    ("written permission", "prior written permission"),
    ("no implied permission", "no permission is implied"),
    ("reverse engineering", "reverse engineer, decompile, disassemble"),
    ("mandatory law exception", "cannot be waived or restricted by contract"),
    ("GitHub platform rights", "github's terms of service"),
    ("third-party licenses", "third-party components"),
    ("prior versions", "prior versions"),
    ("termination", "ends automatically"),
    ("no warranty", "without warranty of any kind"),
]
MIT_MARKERS = ["MIT License", "Permission is hereby granted"]

SPDX_LICENSE = re.compile(r'(?m)^\s*license\s*=')
LICENSE_MIT = re.compile(r'(?m)^\s*license\s*=\s*"MIT"')
WORKSPACE_LICENSE_FILE = re.compile(r'(?m)^\s*license-file\s*=\s*"LICENSE"\s*$')
CRATE_LICENSE_FILE = re.compile(r'(?m)^\s*license-file\.workspace\s*=\s*true\s*$')


def license_text_problems(text):
    out = []
    norm = " ".join(text.split())  # clauses may wrap across lines
    for marker in MIT_MARKERS:
        if marker in norm:
            out.append(f"LICENSE contains MIT text: {marker!r}")
    if not norm.startswith(TITLE):
        out.append(f"LICENSE does not start with the title {TITLE!r}")
    low = norm.lower()
    out += [f"LICENSE is missing the {what} clause ({phrase!r})" for what, phrase in KEY_CLAUSES if phrase not in low]
    return out


def manifest_problems(rel, text, workspace):
    out = []
    if LICENSE_MIT.search(text):
        out.append(f'{rel}: license = "MIT" is not allowed; use license-file')
    elif SPDX_LICENSE.search(text):
        out.append(f"{rel}: SPDX `license = ...` is not allowed; use license-file")
    if workspace and not WORKSPACE_LICENSE_FILE.search(text):
        out.append(f'{rel}: [workspace.package] needs license-file = "LICENSE"')
    if not workspace and not CRATE_LICENSE_FILE.search(text):
        out.append(f"{rel}: needs license-file.workspace = true")
    return out


def problems(root=ROOT):
    """All license policy violations under `root`, as human-readable strings. Empty means OK."""
    root = Path(root)
    out = []
    lic = root / "LICENSE"
    if lic.is_file():
        out += license_text_problems(lic.read_text(encoding="utf-8"))
    else:
        out.append("LICENSE is missing")
    ws = root / "Cargo.toml"
    if ws.is_file():
        out += manifest_problems("Cargo.toml", ws.read_text(encoding="utf-8"), workspace=True)
    else:
        out.append("Cargo.toml is missing")
    for m in sorted(root.glob("crates/*/Cargo.toml")):
        out += manifest_problems(m.relative_to(root).as_posix(), m.read_text(encoding="utf-8"), workspace=False)
    return out


def main():
    found = problems()
    for p in found:
        print(f"license policy: {p}")
    if not found:
        print("license policy: OK")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
