#!/usr/bin/env python3
"""Check that the external tools this template relies on are still current and still the same project.

    python scripts/check_upstream.py              # human report, exit 0
    python scripts/check_upstream.py --strict     # non-zero exit when something needs attention
    python scripts/check_upstream.py --json       # machine readable
    python scripts/check_upstream.py --no-local   # skip the locally installed version (CI)
    python scripts/check_upstream.py --bump rea   # record the latest version as reviewed

Each tool ends in exactly one state:

    OK       pinned version is current and the upstream identity checks pass
    CHECK    a real finding: newer version, repo moved/archived/forked, license changed, ...
    UNKNOWN  a lookup failed (rate limit, network, bad response), so the state could not be decided

Exit codes with --strict (without it the exit code is 0 unless the script itself breaks):

    0 all OK    1 at least one CHECK    2 no CHECK but at least one UNKNOWN    3 internal error
    64 bad command line

A failed lookup is never reported as CHECK. When the GitHub API is unavailable the script falls back to the
metadata of crates.io / npm (repository URL and license). Archived/fork/rename checks need GitHub, so the
tool then stays UNKNOWN unless the registry already shows a real problem.

GitHub token, first match wins: GITHUB_TOKEN, GH_TOKEN, `gh auth token` (when the GitHub CLI is installed).
Standard library only.
"""

import argparse
import http.client
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PIN_FILE = ROOT / "upstream.json"
UA = "rust-starter-upstream-check (https://github.com/dummJo/rust-starter)"

MAX_ATTEMPTS = 3
MAX_WAIT = 20  # seconds; a longer Retry-After / rate-limit reset is reported instead of waited for

EXIT_OK, EXIT_CHECK, EXIT_UNKNOWN, EXIT_INTERNAL, EXIT_USAGE = 0, 1, 2, 3, 64

# Problem kinds. Only NEWER may be bumped without --force; the others question the project itself.
NEWER, IDENTITY, LOCAL = "newer", "identity", "local"


class LookupFailed(Exception):
    """A lookup failed; the message says why. This says nothing about the tool being bad."""


# Anything a malformed-but-successful response can raise while it is being read.
BAD_RESPONSE = (LookupFailed, KeyError, TypeError, AttributeError, ValueError)


def github_token():
    """Token from the environment, else from the GitHub CLI. None when neither exists."""
    for var in ("GITHUB_TOKEN", "GH_TOKEN"):
        if os.environ.get(var):
            return os.environ[var]
    if shutil.which("gh"):
        try:
            p = subprocess.run(["gh", "auth", "token"], capture_output=True, text=True, timeout=10)
        except (OSError, subprocess.SubprocessError):
            return None
        return (p.stdout.strip() or None) if p.returncode == 0 else None
    return None


def _wait_seconds(err):
    """Seconds to wait before retrying after HTTP error `err`, or None when retrying is pointless."""
    h = err.headers or {}
    limited = err.code == 429 or (
        err.code == 403 and (h.get("X-RateLimit-Remaining") == "0" or h.get("Retry-After"))
    )
    if limited:
        if h.get("Retry-After", "").isdigit():
            return int(h["Retry-After"])
        if h.get("X-RateLimit-Reset", "").isdigit():
            return max(0, int(h["X-RateLimit-Reset"]) - int(time.time())) + 1
        return None
    return 2 if err.code in (500, 502, 503, 504) else None


def get(url, token=None, sleep=time.sleep):
    """GET `url` as JSON. Retries short rate limits and 5xx; raises LookupFailed with the reason."""
    headers = {"User-Agent": UA, "Accept": "application/json"}
    if token and "api.github.com" in url:
        headers["Authorization"] = f"Bearer {token}"
    host = url.split("//", 1)[-1].split("/", 1)[0]
    reason = "unknown error"
    for attempt in range(1, MAX_ATTEMPTS + 1):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=30) as r:
                return json.load(r)
        except urllib.error.HTTPError as e:
            wait = _wait_seconds(e)
            reason = f"HTTP {e.code} {e.reason}"
            if e.code in (403, 429) and wait is not None:
                reason += " (rate limited" + ("" if token else ", no GitHub token found") + ")"
                if wait > MAX_WAIT:
                    reason += f", resets in {wait}s"
            if wait is None or wait > MAX_WAIT or attempt == MAX_ATTEMPTS:
                break
            sleep(wait)
        except (OSError, http.client.HTTPException, ValueError) as e:
            # URLError, TimeoutError, ConnectionResetError, IncompleteRead, malformed JSON
            reason = f"{type(e).__name__}: {e}"
            if attempt == MAX_ATTEMPTS:
                break
            sleep(attempt)
    raise LookupFailed(f"{host}: {reason}")


def vkey(v):
    """Comparable tuple of the numeric part of a version; ignores `-prerelease` and `+build`."""
    return tuple(int(x) for x in re.findall(r"\d+", re.split(r"[-+]", v, maxsplit=1)[0])[:4])


def repo_slug(url):
    """Lowercase `owner/name` from a GitHub URL as found in registry metadata, else None."""
    m = re.search(r"github\.com[/:]([^/\s]+)/([^/\s#?]+?)(?:\.git)?/?(?:[#?].*)?$", url or "")
    return f"{m.group(1)}/{m.group(2)}".lower() if m else None


def registry(t, fetch=get):
    """Latest version and identity metadata from crates.io or npm: {latest, repo, license}."""
    if t["kind"] == "crates":
        doc = fetch(f"https://crates.io/api/v1/crates/{t['crate']}")
        c = doc["crate"]
        latest = c.get("max_stable_version") or c["newest_version"]
        lic = next((v.get("license") for v in doc.get("versions", []) if v.get("num") == latest), None)
        return {"latest": latest, "repo": c.get("repository"), "license": lic}
    doc = fetch(f"https://registry.npmjs.org/{t['npm']}/latest")
    repo = doc.get("repository")
    return {
        "latest": doc["version"],
        "repo": repo.get("url") if isinstance(repo, dict) else repo,
        "license": doc.get("license"),
    }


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


def check(name, t, token, local=True, fetch=get, probe_installed=installed):
    """Evaluate one tool. Lists in the result: problems (findings), kinds, errors (failed lookups), notes."""
    r = {"name": name, "pinned": t["pinned"], "problems": [], "kinds": [], "errors": [], "notes": []}

    def problem(kind, msg):
        r["kinds"].append(kind)
        r["problems"].append(msg)

    try:
        reg = registry(t, fetch)
    except BAD_RESPONSE as e:
        r["errors"].append(f"registry lookup failed: {e!s}")
        return r
    r["latest"] = reg["latest"]
    if vkey(reg["latest"]) > vkey(t["pinned"]):
        problem(NEWER, f"newer upstream {reg['latest']} (reviewed {t['pinned']})")
    reg_slug = repo_slug(reg["repo"])
    if reg_slug is None:
        r["notes"].append(f"registry lists no GitHub repository ({reg['repo']!r})")
    elif reg_slug != t["repo"].lower():
        problem(IDENTITY, f"registry points to {reg_slug}, expected {t['repo']}")

    try:
        repo = fetch(f"https://api.github.com/repos/{t['repo']}", token)
        repo_fields = (
            repo.get("pushed_at"),
            repo.get("full_name", ""),
            repo.get("archived"),
            repo.get("fork"),
            (repo.get("license") or {}).get("spdx_id"),
        )
    except BAD_RESPONSE as e:
        r["errors"].append(f"GitHub lookup failed: {e!s}; archived/fork/rename not checked")
        if reg["license"] and reg["license"] != t["license"]:
            problem(IDENTITY, f"license changed: {t['license']} -> {reg['license']} (per registry)")
    else:
        r["pushed_at"], full_name, archived, fork, spdx = repo_fields
        if full_name.lower() != t["repo"].lower():
            problem(IDENTITY, f"repo moved or renamed: now {full_name}")
        if archived:
            problem(IDENTITY, "upstream repo is archived")
        if fork:
            problem(IDENTITY, "upstream repo is a fork; verify you are on the canonical project")
        if spdx != t["license"]:
            problem(IDENTITY, f"license changed: {t['license']} -> {spdx}")

    loc = probe_installed(t) if local else None
    if loc is not None:
        r["installed"] = loc
        if loc in ("not installed", "unknown"):
            r["notes"].append(f"local install: {loc} ({t['install']})")
        elif vkey(loc) < vkey(reg["latest"]):
            problem(LOCAL, f"local {loc} is older than {reg['latest']} ({t['install']})")
    return r


def state(r):
    if r["problems"]:
        return "CHECK"
    return "UNKNOWN" if r["errors"] else "OK"


def exit_code(results):
    states = {state(r) for r in results}
    return EXIT_CHECK if "CHECK" in states else EXIT_UNKNOWN if "UNKNOWN" in states else EXIT_OK


def report(results):
    lines = []
    for r in results:
        lines.append(
            f"[{state(r)}] {r['name']}: pinned {r['pinned']}, latest {r.get('latest', '?')}"
            + (f", installed {r['installed']}" if "installed" in r else "")
        )
        lines += [f"      - {p}" for p in r["problems"]]
        lines += [f"      ? {e}" for e in r["errors"]]
        lines += [f"      . {n}" for n in r["notes"]]
    states = {state(r) for r in results}
    if "CHECK" in states:
        lines.append(
            "\nCHECK: read the upstream changelog. For 'newer upstream', upgrade, then "
            "`python scripts/check_upstream.py --bump <name>`. Any other problem questions the project "
            "itself: investigate before you use or bump it (--bump refuses without --force)."
        )
    if "UNKNOWN" in states:
        lines.append(
            "\nUNKNOWN: a lookup failed, so this is not a finding. Retry later; to avoid GitHub rate "
            "limits set GITHUB_TOKEN or run `gh auth login`."
        )
    return "\n".join(lines)


def bump(pins, results, name, force):
    """Record `latest` as reviewed. Returns (message, exit code)."""
    r = next((x for x in results if x["name"] == name), None)
    if r is None:
        return f"unknown tool {name!r}; known: {', '.join(pins['tools'])}", EXIT_USAGE
    if "latest" not in r:
        return f"cannot bump {name}: {'; '.join(r['errors'])}", EXIT_UNKNOWN
    blockers = [m for k, m in zip(r["kinds"], r["problems"]) if k != NEWER]
    unverified = [f"unverified: {e}" for e in r["errors"]]
    if (blockers or unverified) and not force:
        return (
            f"refusing to bump {name} (use --force after investigating):\n  - "
            + "\n  - ".join(blockers + unverified),
            EXIT_CHECK,
        )
    pins["tools"][name]["pinned"] = r["latest"]
    # Write bytes so Windows does not turn the file into CRLF (.gitattributes wants LF).
    PIN_FILE.write_bytes((json.dumps(pins, indent=2) + "\n").encode("utf-8"))
    return f"{name} pinned at {r['latest']}", EXIT_OK


class Parser(argparse.ArgumentParser):
    """argparse exits 2 on bad usage; that would collide with UNKNOWN."""

    def error(self, message):
        self.print_usage(sys.stderr)
        self.exit(EXIT_USAGE, f"{self.prog}: error: {message}\n")


def main(argv=None):
    ap = Parser()
    ap.add_argument("--strict", action="store_true", help="non-zero exit on CHECK (1) or UNKNOWN (2)")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--no-local", action="store_true", help="ignore locally installed tools (for CI)")
    ap.add_argument("--bump", metavar="NAME")
    ap.add_argument("--force", action="store_true", help="bump even though the check is not clean")
    a = ap.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    pins = json.loads(PIN_FILE.read_text(encoding="utf-8"))
    token = github_token()
    if a.bump and a.bump not in pins["tools"]:
        print(f"unknown tool {a.bump!r}; known: {', '.join(pins['tools'])}", file=sys.stderr)
        return EXIT_USAGE
    names = [a.bump] if a.bump else list(pins["tools"])
    results = [check(n, pins["tools"][n], token, local=not a.no_local) for n in names]

    if a.bump:
        msg, code = bump(pins, results, a.bump, a.force)
        print(msg, file=sys.stderr if code else sys.stdout)
        return code

    if a.json:
        out = [dict(r, state=state(r)) for r in results]
        print(json.dumps({"ok": exit_code(results) == EXIT_OK, "results": out}, indent=2))
    else:
        print(report(results))
    return exit_code(results) if a.strict else EXIT_OK


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:  # noqa: BLE001 - a crash must stay distinguishable from CHECK (exit 1)
        print(f"internal error: {type(e).__name__}: {e}", file=sys.stderr)
        sys.exit(EXIT_INTERNAL)
