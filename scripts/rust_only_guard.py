#!/usr/bin/env python3
"""Check that the program in `crates/` is written in Rust, and nothing else got in through the side door.

    python scripts/rust_only_guard.py                 # this checkout
    python scripts/rust_only_guard.py --root DIR      # any checkout, e.g. a program made by the generator

Exit codes: 0 no problem, 1 at least one problem, 2 bad command line (for example `--root` is not a directory).

What it checks, for every crate in `crates/*`:

  edition      `edition` is 2024, set in the crate or inherited from `[workspace.package]`
  toolchain    `rust-toolchain.toml` exists in the root
  layout       `crates/` and the root `Cargo.toml` exist; every crate directory has a manifest with a [package]
  foreign-source  no source file of another language (see FOREIGN_SUFFIXES) anywhere under `crates/`
  build-script   a build script does not use cc, cmake, bindgen, cxx-build, pyo3-build-config, pkg-config, vcpkg or
                 system-deps, does not ask cargo to link native libraries, and does not run a compiler, an
                 interpreter or a shell (`Command::new`); a program that is not a string literal is refused too
  dependency   no dependency named in BANNED_DEPS or ending in `-sys` / `_sys`, in any dependency table of a crate or in
                 `[workspace.dependencies]`; Cargo.lock is also searched for the BANNED_DEPS names (this catches a
                 transitive `cc`, but not a transitive `*-sys`, because pure Rust crates such as `windows-sys` carry
                 that suffix too)
  links        no `links = ...` in a crate manifest
  extern       no `extern "<ABI>"` other than "Rust" (block or function) and no `#[link(...)]` in any `.rs` under `crates/`

An exception goes in `rust-guard-allow.toml` in the root: one `[[allow]]` table per exception with `rule`, `match` (the
path or crate name from the message, `*` wildcards allowed), `reason` and `approved_by`. The file ships empty. Every
entry needs written approval from dummJo (see docs/LANGUAGE-POLICY.md); the script cannot verify that, so read the git
history of that file. An entry that matches nothing is itself an error, so the list cannot grow silently. `edition`,
`toolchain` and `layout` cannot be allowed.

LIMITS. This is a heuristic, not a proof that the program is pure Rust. It reads text: comments are removed only when
they fill a whole line or sit inside `/* */`; only the entry file of a build script is read (not the modules it
includes); a transitive `*-sys` crate, a proc macro that generates foreign code, a path dependency outside `crates/`,
a workspace member outside `crates/`, a binary blob, inline `asm!`, and a dependency that downloads or compiles other
languages at build time are not detected; `Command::new` with a harmless-looking program name can still run anything.
A passing run means "none of the listed patterns was found". Needs Python 3.11+ (tomllib), standard library only.
"""

import argparse
import fnmatch
import os
import re
import sys
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python < 3.11
    sys.exit("rust_only_guard.py needs Python 3.11 or newer (standard library tomllib)")

ROOT = Path(__file__).resolve().parent.parent
EDITION = "2024"
ALLOW_FILE = "rust-guard-allow.toml"
ALLOWABLE = ("foreign-source", "build-script", "dependency", "links", "extern")

# Source of another language. Lower-case suffixes; the list is explicit on purpose, add to it when you meet a new one.
FOREIGN_SUFFIXES = frozenset(
    ".c .cc .cpp .cxx .c++ .h .hh .hpp .hxx .inl .m .mm .s .asm .cu "
    ".py .pyi .pyx .js .mjs .cjs .jsx .ts .tsx .go .java .kt .kts .scala .cs .fs .vb .zig .swift .dart .rb .php .lua "
    ".pl .nim .f90 .d "
    ".rt".split()  # .rt: Rattle sources (see docs/TOOLS.md)
)

# Crates whose purpose is to build or bind code in another language. Compared after `_` -> `-` and lower-casing.
BANNED_DEPS = frozenset(
    "cc cmake bindgen cxx cxx-build autocxx pyo3 pyo3-build-config pkg-config vcpkg system-deps napi".split()
)
SYS_SUFFIX = re.compile(r"-sys$")
DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")

# `Command::new("<program>")` in a build script: compilers, build tools, interpreters and shells.
FOREIGN_PROGRAMS = frozenset(
    "gcc g++ cc c++ clang clang++ clang-cl cl cmake make gmake ninja msbuild python py node npm go javac java dotnet zig "
    "nasm yasm as ld ar swiftc tsc sh bash cmd powershell pwsh perl ruby".split()
)

BUILD_PATTERNS = [
    (re.compile(r"\bcc\s*::"), "uses the `cc` crate (C/C++ compiler)"),
    (re.compile(r"\bcmake\s*::"), "uses the `cmake` crate"),
    (re.compile(r"\bbindgen\b"), "mentions bindgen"),
    (re.compile(r"\b(?:cxx_build|autocxx\w*)\b"), "uses cxx-build/autocxx"),
    (re.compile(r"\b(?:pyo3_build_config|pkg_config|vcpkg|system_deps)\b"), "uses a native-library discovery crate"),
    (re.compile(r"cargo::?rustc-link-(?:lib|search)"), "asks cargo to link native libraries"),
]
COMMAND_NEW = re.compile(r"\bCommand\s*::\s*new\s*\(\s*([^)]*)")
EXTERN_ABI = re.compile(r'\bextern\s*"(?!Rust")[^"]*"')
LINK_ATTR = re.compile(r"#\s*\[\s*(?:unsafe\s*\(\s*)?link\s*\(")


class Problem:
    """One finding. `rule` and `key` are what an allowlist entry has to match."""

    def __init__(self, rule, key, message):
        self.rule, self.key, self.message = rule, key, message

    def __str__(self):
        return f"[{self.rule}] {self.message}"


def norm(name):
    return name.lower().replace("_", "-")


def banned_dependency(name, include_sys=True):
    n = norm(name)
    return n in BANNED_DEPS or (include_sys and bool(SYS_SUFFIX.search(n)))


def strip_comments(text):
    """Drop `/* */` blocks (keeping line numbers) and whole-line `//` comments. Heuristic, see LIMITS."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group().count("\n"), text, flags=re.S)
    return re.sub(r"(?m)^[ \t]*//.*$", "", text)


def line_of(text, pos):
    return text.count("\n", 0, pos) + 1


def read_toml(path, rel, found):
    """Parsed TOML or None; a file that cannot be read or parsed is reported, never skipped."""
    try:
        with open(path, "rb") as f:
            return tomllib.load(f)
    except (OSError, tomllib.TOMLDecodeError) as e:
        found.append(Problem("layout", rel, f"{rel}: cannot read: {e}"))
        return None


def dependency_tables(doc):
    """(table name, {dependency: spec}) for the plain and the target-specific dependency tables."""
    for table in DEP_TABLES:
        yield table, doc.get(table, {})
    for target, body in doc.get("target", {}).items():
        for table in DEP_TABLES:
            yield f"target.{target}.{table}", body.get(table, {})


def check_dependencies(rel, tables, found):
    for table, deps in tables:
        for name, spec in deps.items():
            real = spec.get("package", name) if isinstance(spec, dict) else name
            if banned_dependency(real):
                found.append(
                    Problem("dependency", norm(real), f"{rel}: [{table}] depends on `{real}` (native or foreign-language bridge)")
                )


def check_build_script(root, path, found):
    rel = path.relative_to(root).as_posix()
    try:
        text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
    except OSError as e:
        found.append(Problem("build-script", rel, f"{rel}: cannot read: {e}"))
        return
    for rx, what in BUILD_PATTERNS:
        for m in rx.finditer(text):
            found.append(Problem("build-script", rel, f"{rel}:{line_of(text, m.start())}: build script {what}"))
    for m in COMMAND_NEW.finditer(text):
        arg = m.group(1).strip()
        where = f"{rel}:{line_of(text, m.start())}"
        literal = re.fullmatch(r'"([^"]*)"', arg)
        if not literal:
            found.append(
                Problem("build-script", rel, f"{where}: build script runs a program that is not a string literal ({arg[:40]!r}); cannot tell what it runs")
            )
            continue
        program = re.sub(r"[-.\d]+$", "", re.split(r"[\\/]", literal.group(1))[-1].lower().removesuffix(".exe"))
        if program in FOREIGN_PROGRAMS:
            found.append(Problem("build-script", rel, f"{where}: build script runs `{literal.group(1)}` (compiler, build tool, interpreter or shell)"))


def check_rust_sources(root, crates_dir, found):
    for path in sorted(crates_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        try:
            text = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        except OSError as e:
            found.append(Problem("extern", rel, f"{rel}: cannot read: {e}"))
            continue
        for rx, what in ((EXTERN_ABI, "extern with a non-Rust ABI"), (LINK_ATTR, "#[link(...)] attribute")):
            for m in rx.finditer(text):
                found.append(Problem("extern", rel, f"{rel}:{line_of(text, m.start())}: {what}: `{m.group().strip()}`"))


def check_foreign_sources(root, crates_dir, found):
    for here, _dirs, files in os.walk(crates_dir):
        for name in sorted(files):
            if Path(name).suffix.lower() in FOREIGN_SUFFIXES:
                rel = (Path(here) / name).relative_to(root).as_posix()
                found.append(Problem("foreign-source", rel, f"{rel}: source file of another language ({Path(name).suffix.lower()}) in crates/"))


def check_lock(root, found):
    lock = root / "Cargo.lock"
    if not lock.is_file():
        return
    doc = read_toml(lock, "Cargo.lock", found)
    if doc is None:
        return
    for pkg in doc.get("package", []):
        name = pkg.get("name", "")
        if banned_dependency(name, include_sys=False):
            found.append(Problem("dependency", norm(name), f"Cargo.lock: contains `{name}` (native or foreign-language bridge, direct or transitive)"))


def find(root):
    """Every finding under `root`, before the allowlist is applied."""
    root = Path(root)
    found = []
    crates_dir = root / "crates"
    ws_path = root / "Cargo.toml"
    ws = read_toml(ws_path, "Cargo.toml", found) if ws_path.is_file() else None
    if not ws_path.is_file():
        found.append(Problem("layout", "Cargo.toml", "Cargo.toml is missing in the root"))
    if not (root / "rust-toolchain.toml").is_file():
        found.append(Problem("toolchain", "rust-toolchain.toml", "rust-toolchain.toml is missing in the root"))
    if not crates_dir.is_dir():
        found.append(Problem("layout", "crates", "crates/ is missing"))
        return found

    ws = ws or {}
    ws_edition = ws.get("workspace", {}).get("package", {}).get("edition")
    check_dependencies("Cargo.toml", [("workspace.dependencies", ws.get("workspace", {}).get("dependencies", {}))], found)

    for crate in sorted(p for p in crates_dir.iterdir() if p.is_dir()):
        manifest = crate / "Cargo.toml"
        rel = manifest.relative_to(root).as_posix()
        doc = read_toml(manifest, rel, found) if manifest.is_file() else None
        if not manifest.is_file():
            found.append(Problem("layout", rel, f"{rel}: crate directory without a Cargo.toml"))
            continue
        if doc is None:
            continue
        pkg = doc.get("package")
        if not isinstance(pkg, dict):
            found.append(Problem("layout", rel, f"{rel}: no [package] table (a nested workspace or virtual manifest hides crates from this check)"))
            continue
        edition = pkg.get("edition")
        if edition == {"workspace": True}:
            edition = ws_edition
            if edition is None:
                found.append(Problem("edition", rel, f"{rel}: inherits the edition but [workspace.package] sets none (Cargo then uses 2015)"))
                continue
        if edition != EDITION:
            found.append(Problem("edition", rel, f"{rel}: edition is {edition!r}, must be {EDITION!r}" if edition else f"{rel}: edition not set (Cargo then uses 2015), must be {EDITION!r}"))
        if "links" in pkg:
            found.append(Problem("links", rel, f"{rel}: `links = {pkg['links']!r}` declares a native library"))
        check_dependencies(rel, dependency_tables(doc), found)

        build = pkg.get("build")
        scripts = {crate / "build.rs"} if build is None else {crate / build} if isinstance(build, str) else set()
        for script in sorted(s for s in scripts if s.is_file()):
            check_build_script(root, script, found)

    check_foreign_sources(root, crates_dir, found)
    check_rust_sources(root, crates_dir, found)
    check_lock(root, found)
    return found


def load_allowlist(root, found):
    """Valid allowlist entries as (rule, pattern). Malformed entries are reported, never ignored."""
    path = Path(root) / ALLOW_FILE
    if not path.is_file():
        return []
    doc = read_toml(path, ALLOW_FILE, found)
    entries = []
    raw = (doc or {}).get("allow", [])
    if not isinstance(raw, list):
        found.append(Problem("allowlist", ALLOW_FILE, f"{ALLOW_FILE}: use [[allow]] tables"))
        return entries
    for i, entry in enumerate(raw, 1):
        where = f"{ALLOW_FILE} entry {i}"
        fields = {k: entry.get(k) for k in ("rule", "match", "reason", "approved_by")} if isinstance(entry, dict) else {}
        missing = [k for k, v in fields.items() if not (isinstance(v, str) and v.strip())] if fields else ["rule", "match", "reason", "approved_by"]
        if missing:
            found.append(Problem("allowlist", where, f"{where}: needs non-empty {', '.join(missing)}"))
        elif fields["rule"] not in ALLOWABLE:
            found.append(Problem("allowlist", where, f"{where}: rule {fields['rule']!r} cannot be allowed; choose one of {', '.join(ALLOWABLE)}"))
        else:
            entries.append((fields["rule"], fields["match"]))
    return entries


def problems(root=ROOT):
    """All problems under `root` after the allowlist, as strings. Empty means none of the patterns was found."""
    root = Path(root)
    found = find(root)
    meta = []
    allowed = load_allowlist(root, meta)
    used = set()
    out = []
    for p in found:
        hit = [e for e in allowed if e[0] == p.rule and fnmatch.fnmatchcase(p.key, e[1])]
        if hit:
            used.update(hit)
        else:
            out.append(p)
    meta += [
        Problem("allowlist", f"{r}:{m}", f"{ALLOW_FILE}: entry rule={r!r} match={m!r} matches nothing; remove it")
        for r, m in allowed
        if (r, m) not in used
    ]
    return [str(p) for p in out + meta]


def crate_count(root):
    d = Path(root) / "crates"
    return sum(1 for p in d.iterdir() if p.is_dir()) if d.is_dir() else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description="Check that the program in crates/ is Rust (heuristic, not proof).")
    ap.add_argument("--root", type=Path, default=ROOT, help="checkout to check (default: this one)")
    a = ap.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    if not a.root.is_dir():
        print(f"rust-only guard: --root {a.root} is not a directory", file=sys.stderr)
        return 2
    found = problems(a.root)
    for p in found:
        print(f"rust-only guard: {p}")
    if found:
        print(f"rust-only guard: FAILED with {len(found)} problem(s). Rules and the allowlist: docs/LANGUAGE-POLICY.md")
        return 1
    print(f"rust-only guard: OK ({crate_count(a.root)} crates; heuristic, not proof of pure Rust)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
