#!/usr/bin/env python3
"""Create a new program repository from this template and rename the starter crates.

    python scripts/new-from-starter.py my-tool --dry-run          # show the plan, change nothing
    python scripts/new-from-starter.py my-tool                    # ask, then create dummJo/my-tool (public)
    python scripts/new-from-starter.py my-tool --local-from .     # offline trial on a copy, no GitHub

Real run, in order:
  1. preflight (gh, git, cargo, gh login, template flag, target repo must not exist yet)
  2. `gh repo create <owner>/<name> --template dummJo/ferrule --public`   (asks you to type the repo name;
     the template slug is TEMPLATE_REPO below, override with --template-repo OWNER/REPO)
  3. `gh repo clone` into <parent>/<name>
  4. rename starter-core / starter-cli / the `starter` binary, use-paths, tests, README, Cargo.lock; drop the
     template-only files (this script, its tests, docs/NEW-PROGRAM.md); then run scripts/rust_only_guard.py on the
     result (the program in crates/ must be Rust; a failure stops here, before any check or commit)
  5. `cargo fmt --all`, then fmt --check, clippy -D warnings and tests (same as CI)
  6. commit locally when step 5 passed. Nothing is pushed.

The new repository inherits the proprietary LICENSE (written permission required) and `license-file` in Cargo; the
rename fails if MIT text or `license = "MIT"` shows up. A public repository is visible, not open source.
Public repos must not contain prices/rates, client personal data or credentials: read docs/NEW-PROGRAM.md.
Standard library only; needs gh, git and cargo on PATH (--local-from needs only cargo).
"""

import argparse
import importlib.util
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The one place that names the template repository. Everything else (flags, plan output, name checks, tests) reads it.
TEMPLATE_REPO = "dummJo/ferrule"
TEMPLATE_OWNER, TEMPLATE_NAME = TEMPLATE_REPO.split("/", 1)
DEFAULT_OWNER = TEMPLATE_OWNER  # owner of the new repository unless --owner is given
LEGACY_TEMPLATE_NAMES = {"rust-starter"}  # the template's former name; still refused as a program name
REPO_SLUG_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9._-]+$")

NAME_RE = re.compile(r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$")
MAX_NAME = 40  # `<name>-core` must stay a sane crate name
RESERVED = {"test", "core", "std", "alloc", "proc-macro", "build", "deps", "examples", "self", "super", "crate"}

SKIP_DIRS = {".git", "target", "__pycache__"}
TEXT_SUFFIXES = {".toml", ".rs", ".md", ".lock", ".py", ".yml", ".yaml", ".json"}
# Present in the template only; meaningless in a program repository.
TEMPLATE_ONLY = [
    "scripts/new-from-starter.py",
    "scripts/test_new_from_starter.py",
    "docs/NEW-PROGRAM.md",
    # Template branding: the logo, its test and the naming rules belong to the template, not to a program built on it.
    "assets/ferrule.svg",
    "scripts/test_brand_assets.py",
    "scripts/test_readme.py",
    "docs/BRANDING.md",
]

CLONE_ATTEMPTS = 6  # a repo created from a template is populated asynchronously

# Text between these markers (markers included) is about the template itself and is cut from the new repo.
TEMPLATE_SECTION = re.compile(r"<!-- template-only:start -->.*?<!-- template-only:end -->\n?", re.S)

_SPEC = importlib.util.spec_from_file_location("license_policy", Path(__file__).with_name("license_policy.py"))
license_policy = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(license_policy)

_SPEC = importlib.util.spec_from_file_location("rust_only_guard", Path(__file__).with_name("rust_only_guard.py"))
rust_only_guard = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(rust_only_guard)


class Fail(Exception):
    """A step failed; the message is for the user."""


def validate_name(name):
    """Return the name or raise Fail. Lowercase kebab-case so it is valid for repo, crate and binary."""
    if not NAME_RE.match(name):
        raise Fail(f"invalid name {name!r}: use lowercase letters, digits and single hyphens, starting with a letter")
    if len(name) > MAX_NAME:
        raise Fail(f"name is longer than {MAX_NAME} characters")
    if name in RESERVED or name == "starter" or name == TEMPLATE_NAME or name in LEGACY_TEMPLATE_NAMES:
        raise Fail(f"name {name!r} is reserved or is the template's own name; choose another")
    return name


def derive(name):
    return {
        "name": name,
        "core": f"{name}-core",
        "cli": f"{name}-cli",
        "core_ident": name.replace("-", "_") + "_core",
    }


def replacements(name, owner, template):
    """Ordered (regex, replacement) pairs applied to every text file. Order matters: slug first.

    The template's files carry TEMPLATE_REPO. `template` (from --template-repo) is replaced as well when it differs,
    e.g. a fork whose files name the fork.
    """
    d = derive(name)
    slugs = list(dict.fromkeys([TEMPLATE_REPO, template]))
    return [
        *[(re.escape(slug), f"{owner}/{name}") for slug in slugs],
        (re.escape(f"{TEMPLATE_NAME}-upstream-check"), f"{name}-upstream-check"),
        (r"starter-core", d["core"]),
        (r"starter-cli", d["cli"]),
        (r"starter_core", d["core_ident"]),
        (r"CARGO_BIN_EXE_starter\b", f"CARGO_BIN_EXE_{name}"),
        (r'(?m)^name = "starter"$', f'name = "{name}"'),
        (r"\bstarter\(\)", "cli()"),
        (r"Starter command line\.", f"Command line of {name}."),
        (r"the starter workspace\. Rename and replace\.", f"{name}."),
    ]


def readme(name, template):
    return f"""# {name}

TODO: one sentence on what {name} does.

## Layout

```
crates/{name}-core   library with the logic (unit tests)
crates/{name}-cli    thin binary `{name}` (integration test against the built binary)
scripts/check_upstream.py   are the tracked developer tools still current and still the same project?
upstream.json        versions the tools were last reviewed against
```

## Local checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check        # cargo install cargo-deny --locked
python scripts/license_policy.py
python scripts/rust_only_guard.py
python -m unittest discover -s scripts -p "test_*.py"
python scripts/check_upstream.py
```

## Language

The program in `crates/` is Rust. `scripts/*.py` is Python tooling for checks and upstream tracking; it is not part of
the program. `scripts/rust_only_guard.py` fails on other-language sources, build scripts that call compilers, `-sys`
dependencies and `extern "C"` in `crates/` (a heuristic, not proof). An exception needs written approval from the
copyright holder and goes into `rust-guard-allow.toml`. See `docs/LANGUAGE-POLICY.md`.

## Notes

- `rust-version` in `Cargo.toml` is the oldest compiler CI checks; raise it only when you need to.
- `panic = "abort"` and `strip` in the release profile make smaller binaries but remove backtraces; change them
  if you need to debug release builds.
- Do not commit prices or rates, personal data of clients, or credentials, even if the repository is private.
- See `docs/TOOLS.md` before using rust-anything or REA, `docs/DISTRIBUTION.md` before publishing a release, and
  `docs/LANGUAGE-POLICY.md` before adding anything that is not Rust.

## License

Proprietary: DummVinci Proprietary License (Written Permission Required), see `LICENSE`. Any use needs prior written
permission from the copyright holder; ask through the contact listed on https://github.com/dummJo, and do not put
confidential data in public issues. A public repository is visible, not open source. Third-party dependencies keep
their own licenses. `python scripts/license_policy.py` (also run by the tests) fails if the license drifts to MIT.

Created from the `{template}` template.
"""


def text_files(root):
    for p in sorted(root.rglob("*")):
        if p.is_file() and p.suffix in TEXT_SUFFIXES and not (set(p.relative_to(root).parts) & SKIP_DIRS):
            yield p


def rename_tree(root, name, owner, template):
    """Rename the starter identifiers under `root`. Returns {relative path: number of edits}."""
    for rel in TEMPLATE_ONLY:
        gone = root / rel
        gone.unlink(missing_ok=True)
        if gone.parent != root and gone.parent.is_dir() and not any(gone.parent.iterdir()):
            gone.parent.rmdir()  # e.g. assets/ once the logo is gone
    rules = [(re.compile(rx), rep) for rx, rep in replacements(name, owner, template)]
    edits = {}
    for p in text_files(root):
        try:
            old = p.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        new, n = TEMPLATE_SECTION.subn("", old) if p.suffix == ".md" else (old, 0)
        for rx, rep in rules:
            new, k = rx.subn(rep, new)
            n += k
        if n:
            p.write_bytes(new.encode("utf-8"))  # bytes: keep LF on Windows (.gitattributes wants LF)
            edits[p.relative_to(root).as_posix()] = n
    d = derive(name)
    for old_dir, new_dir in (("starter-core", d["core"]), ("starter-cli", d["cli"])):
        src = root / "crates" / old_dir
        if not src.is_dir():
            raise Fail(f"template layout changed: crates/{old_dir} not found")
        src.rename(root / "crates" / new_dir)
    (root / "README.md").write_bytes(readme(name, template).encode("utf-8"))
    edits["README.md"] = edits.get("README.md", 0) + 1
    left = leftovers(root)
    if left:
        raise Fail("template names left after rename:\n  " + "\n  ".join(left))
    check_license(root)
    check_rust_only(root)
    return edits


def check_license(root):
    """Fail unless `root` still carries the proprietary LICENSE and license-file manifests (no MIT)."""
    bad = license_policy.problems(root)
    if bad:
        raise Fail("license policy violated after rename:\n  " + "\n  ".join(bad))


def check_rust_only(root):
    """Fail unless the program under `root` passes scripts/rust_only_guard.py (a heuristic, see its docstring)."""
    bad = rust_only_guard.problems(root)
    if bad:
        raise Fail("rust-only guard failed after rename (the program in crates/ must be Rust):\n  " + "\n  ".join(bad))


def leftovers(root):
    """Lines that still mention `starter` (any case) in text files, as 'path:line: text'.

    README.md is skipped: it is generated and credits the template on purpose.
    """
    out = []
    for p in text_files(root):
        if p.relative_to(root).as_posix() == "README.md":
            continue
        try:
            lines = p.read_text(encoding="utf-8").splitlines()
        except UnicodeDecodeError:
            continue
        out += [
            f"{p.relative_to(root).as_posix()}:{i}: {line.strip()[:100]}"
            for i, line in enumerate(lines, 1)
            if re.search("starter", line, re.I)
        ]
    return out


def sh(cmd, cwd=None, capture=False):
    """Run a command, echoing it. Returns the CompletedProcess; never raises on a non-zero exit."""
    print("$ " + " ".join(str(c) for c in cmd), flush=True)
    return subprocess.run(cmd, cwd=cwd, text=True, capture_output=capture)


def need(tool):
    if not shutil.which(tool):
        raise Fail(f"`{tool}` not found on PATH")


def preflight(owner, name, template, dest):
    """Read-only checks. Raises Fail with the first blocker."""
    for tool in ("gh", "git", "cargo"):
        need(tool)
    if sh(["gh", "auth", "status"], capture=True).returncode != 0:
        raise Fail("gh is not logged in: run `gh auth login`")
    r = sh(["gh", "repo", "view", template, "--json", "isTemplate", "--jq", ".isTemplate"], capture=True)
    if r.returncode != 0:
        raise Fail(f"cannot read template {template}: {r.stderr.strip()}")
    if r.stdout.strip() != "true":
        raise Fail(f"{template} is not marked as a template repository (repo Settings > Template repository)")
    r = sh(["gh", "repo", "view", f"{owner}/{name}", "--json", "name"], capture=True)
    if r.returncode == 0:
        raise Fail(f"{owner}/{name} already exists")
    if "Could not resolve to a Repository" not in r.stderr:
        raise Fail(f"cannot tell whether {owner}/{name} exists: {r.stderr.strip()}")
    if dest.exists():
        raise Fail(f"{dest} already exists")


def confirm(owner, name, visibility, assume_yes):
    target = f"{owner}/{name}"
    if assume_yes:
        return
    if not sys.stdin.isatty():
        raise Fail("not interactive: pass --yes to confirm creating the repository, or use --dry-run")
    answer = input(f"This creates the {visibility.upper()} GitHub repository {target}. Type {target} to continue: ")
    if answer.strip() != target:
        raise Fail("confirmation did not match; nothing was created")


def clone_with_retry(target, dest, sleep=time.sleep):
    for attempt in range(1, CLONE_ATTEMPTS + 1):
        if sh(["gh", "repo", "clone", target, str(dest)], capture=True).returncode == 0:
            return
        if attempt < CLONE_ATTEMPTS:
            print(f"clone not ready yet (attempt {attempt}/{CLONE_ATTEMPTS}), waiting", flush=True)
            sleep(5)
    raise Fail(f"could not clone {target}; the repository exists, clone it by hand and rerun the rename")


def run_checks(dest):
    """fmt (apply, then verify), clippy and tests. Raises Fail on the first failure."""
    need("cargo")
    steps = [
        ["cargo", "fmt", "--all"],  # a longer name can change line wrapping; formatting is not logic
        ["cargo", "fmt", "--all", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"],
        ["cargo", "test", "--workspace"],
    ]
    for cmd in steps:
        if sh(cmd, cwd=dest).returncode != 0:
            raise Fail(f"`{' '.join(cmd)}` failed")


def copy_template(src, dest):
    if not (src / "Cargo.toml").is_file() or not (src / "crates" / "starter-core").is_dir():
        raise Fail(f"{src} does not look like the {TEMPLATE_NAME} template")
    shutil.copytree(src, dest, ignore=shutil.ignore_patterns(*SKIP_DIRS))


def print_plan(owner, name, template, visibility, dest, edits):
    d = derive(name)
    print(f"\nPlan for {owner}/{name} ({visibility}) in {dest}")
    print(f"  gh repo create {owner}/{name} --template {template} --{visibility}")
    print(f"  gh repo clone {owner}/{name} {dest}")
    print(f"  rename: starter-core -> {d['core']}, starter-cli -> {d['cli']}, binary starter -> {d['name']},")
    print(f"          starter_core -> {d['core_ident']}, {template} -> {owner}/{name}")
    print("  remove: " + ", ".join(TEMPLATE_ONLY) + "; cut <!-- template-only --> sections from docs")
    print("  keep: proprietary LICENSE + license-file in Cargo (rename fails on MIT text or license = \"MIT\")")
    print("  rust_only_guard.py on the renamed tree (non-Rust sources, build scripts calling compilers, *-sys, extern \"C\")")
    print("  cargo fmt --all; cargo fmt --all --check; cargo clippy ... -D warnings; cargo test --workspace")
    print("  git commit (local only, nothing is pushed)")
    if edits is not None:
        print("\nRename preview on a temporary copy of this checkout (file: edits):")
        for f, n in sorted(edits.items()):
            print(f"  {f}: {n}")


def main(argv=None):
    ap = argparse.ArgumentParser(description=f"New program repository from the {TEMPLATE_NAME} template.")
    ap.add_argument("name", help="repository / program name: lowercase kebab-case, e.g. my-tool")
    ap.add_argument("--owner", default=DEFAULT_OWNER)
    ap.add_argument(
        "--template-repo",
        "--template",  # earlier spelling, kept so existing command lines keep working
        dest="template_repo",
        metavar="OWNER/REPO",
        default=TEMPLATE_REPO,
        help=f"GitHub template repository to create from (default {TEMPLATE_REPO})",
    )
    ap.add_argument("--private", action="store_true", help="create a private repo (default: public)")
    ap.add_argument("--parent", type=Path, help="directory that will contain the new checkout (default: next to this one)")
    ap.add_argument("--dry-run", action="store_true", help="print the plan and run read-only checks only")
    ap.add_argument("--yes", action="store_true", help="skip the typed confirmation")
    ap.add_argument("--local-from", type=Path, metavar="DIR", help="copy this template checkout instead of using GitHub")
    ap.add_argument("--skip-checks", action="store_true", help="rename only; no cargo run, no commit")
    a = ap.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return run(a)
    except Fail as e:
        print(f"error: {e}", file=sys.stderr)
        return 1


def run(a):
    name = validate_name(a.name)
    template = a.template_repo
    if not REPO_SLUG_RE.match(template):
        raise Fail(f"invalid --template-repo {template!r}: expected OWNER/REPO")
    visibility = "private" if a.private else "public"
    parent = (a.parent or ROOT.parent).resolve()
    dest = parent / name

    if a.local_from:
        if a.dry_run:
            raise Fail("--dry-run is for the GitHub flow; --local-from already touches only a copy")
        if dest.exists():
            raise Fail(f"{dest} already exists")
        print(f"Local trial: copying {a.local_from.resolve()} to {dest} (no GitHub, no git)")
        copy_template(a.local_from.resolve(), dest)
        edits = rename_tree(dest, name, a.owner, template)
        print(f"renamed: {sum(edits.values())} edits in {len(edits)} files")
        if not a.skip_checks:
            run_checks(dest)
        print(f"\nOK: {dest} renamed to {name}" + ("" if a.skip_checks else " and passes fmt, clippy and tests"))
        return 0

    with tempfile.TemporaryDirectory() as tmp:
        preview = Path(tmp) / name
        copy_template(ROOT, preview)
        edits = rename_tree(preview, name, a.owner, template)
        print_plan(a.owner, name, template, visibility, dest, edits)

    if a.dry_run:
        try:
            preflight(a.owner, name, template, dest)
            print("\npreflight: OK")
        except Fail as e:
            print(f"\npreflight would fail: {e}")
        print("\n--dry-run: nothing was created.")
        return 0

    preflight(a.owner, name, template, dest)
    confirm(a.owner, name, visibility, a.yes)
    r = sh(["gh", "repo", "create", f"{a.owner}/{name}", "--template", template, f"--{visibility}"])
    if r.returncode != 0:
        raise Fail("gh repo create failed; nothing to clean up locally")
    clone_with_retry(f"{a.owner}/{name}", dest)
    edits = rename_tree(dest, name, a.owner, template)
    print(f"renamed: {sum(edits.values())} edits in {len(edits)} files")
    if a.skip_checks:
        print(f"\n--skip-checks: renamed, not verified, not committed. Review `git -C {dest} diff`.")
        return 0
    run_checks(dest)
    if sh(["git", "add", "-A"], cwd=dest).returncode or sh(
        ["git", "commit", "-m", f"Rename starter crates to {name}"], cwd=dest
    ).returncode:
        raise Fail(f"checks passed but the commit failed; review `git -C {dest} status`")
    print(f"\nOK: {a.owner}/{name} created, renamed and verified, committed locally in {dest}.")
    print(f"Review, then publish with: git -C {dest} push")
    return 0


if __name__ == "__main__":
    sys.exit(main())
