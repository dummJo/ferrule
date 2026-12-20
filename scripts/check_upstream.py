#!/usr/bin/env python3
"""Check that the external tools this template relies on are still current and still the same project.

    python scripts/check_upstream.py            # human table, exit 0
    python scripts/check_upstream.py --strict   # exit 1 when anything is outdated or suspicious
    python scripts/check_upstream.py --json     # machine readable (used by CI)
    python scripts/check_upstream.py --bump rea # record the latest version as reviewed

Run it before you use rust-anything or REA. It only reads public registries and the GitHub API
(set GITHUB_TOKEN to avoid rate limits). Standard library only.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PIN_FILE = ROOT / "upstream.json"
UA = "rust-starter-upstream-check (https://github.com/dummJo/rust-starter)"


def get(url, token=None):
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "application/json"})
    if token and "api.github.com" in url:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.load(r)


def vkey(v):
    return tuple(int(x) for x in re.findall(r"\d+", v.split("-")[0])[:4])


def latest_registry(t):
    if t["kind"] == "crates":
        c = get(f"https://crates.io/api/v1/crates/{t['crate']}")["crate"]
        return c.get("max_stable_version") or c["newest_version"]
    return get(f"https://registry.npmjs.org/{t['npm']}/latest")["version"]


def installed(t):
    cmd = t.get("local_cmd")
    if not cmd:
        return None
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=20).stdout
    except (OSError, subprocess.SubprocessError):
        return "not installed"
    m = re.search(r"\d+\.\d+\.\d+", out)
    return m.group(0) if m else "unknown"


def check(name, t, token):
    r = {"name": name, "pinned": t["pinned"], "problems": []}
    try:
        r["latest"] = latest_registry(t)
        repo = get(f"https://api.github.com/repos/{t['repo']}", token)
    except (urllib.error.URLError, KeyError, ValueError) as e:
        r["problems"].append(f"lookup failed: {e}")
        return r
    r["pushed_at"] = repo.get("pushed_at")
    if vkey(r["latest"]) > vkey(t["pinned"]):
        r["problems"].append(f"newer upstream {r['latest']} (reviewed {t['pinned']})")
    if repo.get("full_name", "").lower() != t["repo"].lower():
        r["problems"].append(f"repo moved or renamed: now {repo.get('full_name')}")
    if repo.get("archived"):
        r["problems"].append("upstream repo is archived")
    if repo.get("fork"):
        r["problems"].append("upstream repo is a fork; verify you are on the canonical project")
    spdx = (repo.get("license") or {}).get("spdx_id")
    if spdx != t["license"]:
        r["problems"].append(f"license changed: {t['license']} -> {spdx}")
    loc = installed(t)
    if loc is not None:
        r["installed"] = loc
        if loc in ("not installed", "unknown"):
            r["problems"].append(f"local install: {loc} ({t['install']})")
        elif vkey(loc) < vkey(r["latest"]):
            r["problems"].append(f"local {loc} is older than {r['latest']} ({t['install']})")
    return r


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--bump", metavar="NAME")
    a = ap.parse_args()
    pins = json.loads(PIN_FILE.read_text(encoding="utf-8"))
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    results = [check(n, t, token) for n, t in pins["tools"].items()]

    if a.bump:
        r = next((x for x in results if x["name"] == a.bump), None)
        if not r or "latest" not in r:
            sys.exit(f"cannot bump {a.bump}")
        pins["tools"][a.bump]["pinned"] = r["latest"]
        PIN_FILE.write_text(json.dumps(pins, indent=2) + "\n", encoding="utf-8")
        print(f"{a.bump} pinned at {r['latest']}")
        return 0

    bad = [r for r in results if r["problems"]]
    if a.json:
        print(json.dumps({"ok": not bad, "results": results}, indent=2))
    else:
        for r in results:
            state = "OK" if not r["problems"] else "CHECK"
            print(f"[{state}] {r['name']}: pinned {r['pinned']}, latest {r.get('latest', '?')}"
                  + (f", installed {r['installed']}" if "installed" in r else ""))
            for p in r["problems"]:
                print(f"      - {p}")
        if bad:
            print("\nRead the upstream changelog, upgrade, then: python scripts/check_upstream.py --bump <name>")
    return 1 if (bad and a.strict) else 0


if __name__ == "__main__":
    sys.exit(main())
