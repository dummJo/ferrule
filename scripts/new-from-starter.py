#!/usr/bin/env python3
"""Generate a program from Ferrule, with a fresh local Git history by default.

    python scripts/new-from-starter.py my-tool --dry-run
    python scripts/new-from-starter.py my-tool --local-only --source-dir .

Copies start from committed files, preserve LICENSE, and run the license and
Rust guards plus the Cargo checks before committing. See docs/NEW-PROGRAM.md.
Only --create-remote requests a GitHub repository. Nothing is pushed.
"""

import argparse
import importlib.util
import os
import re
import shutil
import stat
import subprocess
import sys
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
# README illustrations of the template (light and dark of each). Listed by name, not by glob: only these eight files
# are the template's; an unrelated file a fork keeps in assets/ must survive generation.
TEMPLATE_ART = [f"assets/art/{kind}-{theme}.svg" for kind in ("architecture", "flow", "hero", "license") for theme in ("dark", "light")]
# Present in the template only; meaningless in a program repository.
TEMPLATE_ONLY = [
    "scripts/new-from-starter.py",
    "scripts/test_new_from_starter.py",
    "docs/NEW-PROGRAM.md",
    # Template branding: the logo, its test and the naming rules belong to the template, not to a program built on it.
    "assets/ferrule.svg",
    "scripts/test_brand_assets.py",
    "scripts/test_readme.py",
    "scripts/test_authorship.py",
    "docs/AUTHENTICITY.md",
    "docs/BRANDING.md",
    "docs/site/index.html",
    *TEMPLATE_ART,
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
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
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

Created from `{template}`.
"""


def text_files(root):
    for p in sorted(root.rglob("*")):
        if p.is_file() and p.suffix in TEXT_SUFFIXES and not (set(p.relative_to(root).parts) & SKIP_DIRS):
            yield p


def rename_tree(root, name, owner, template):
    """Rename the starter identifiers under `root`. Returns {relative path: number of edits}."""
    for path in root.rglob("*"):
        if path.is_symlink():
            raise Fail(f"cannot rename a checkout containing a symbolic link: {path.relative_to(root)}")
    for rel in TEMPLATE_ONLY:
        gone = root / rel
        gone.unlink(missing_ok=True)
    for rel in TEMPLATE_ONLY:
        folder = (root / rel).parent
        while folder != root and folder.is_dir() and not any(folder.iterdir()):
            folder.rmdir()  # e.g. assets/art/, then assets/, once only template files lived there
            folder = folder.parent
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


def preflight_remote(target, template):
    need("gh")
    if sh(["gh", "auth", "status"], capture=True).returncode != 0:
        raise Fail("gh is not logged in: run `gh auth login`")
    if template is not None:
        r = sh(["gh", "repo", "view", template, "--json", "isTemplate", "--jq", ".isTemplate"], capture=True)
        if r.returncode != 0:
            raise Fail(f"cannot read template {template}: {r.stderr.strip()}")
        if r.stdout.strip() != "true":
            raise Fail(f"{template} is not marked as a template repository; use --method copy (the default)")
    if target is None:
        return
    r = sh(["gh", "repo", "view", target, "--json", "name"], capture=True)
    if r.returncode == 0:
        raise Fail(f"{target} already exists")
    if "Could not resolve to a Repository" not in r.stderr:
        raise Fail(f"cannot tell whether {target} exists: {r.stderr.strip()}")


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


def retry_readonly_unlink(func, path, exc_info):
    error = exc_info[1]
    if os.name != "nt" or func is not os.unlink or not isinstance(error, PermissionError):
        raise error
    # Git for Windows makes cloned pack files read-only.
    if not Path(path).stat().st_file_attributes & stat.FILE_ATTRIBUTE_READONLY:
        raise error
    os.chmod(path, stat.S_IWRITE)
    os.unlink(path)


def run_checks(dest, offline=False):
    """fmt (apply, then verify), clippy and tests. Raises Fail on the first failure."""
    network = ["--offline"] if offline else []
    steps = [
        ["cargo", "fmt", "--all"],  # a longer name can change line wrapping; formatting is not logic
        ["cargo", "fmt", "--all", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--locked", *network, "--", "-D", "warnings"],
        ["cargo", "test", "--workspace", "--locked", *network],
    ]
    for cmd in steps:
        if sh(cmd, cwd=dest).returncode != 0:
            raise Fail(f"`{' '.join(cmd)}` failed")


def main(argv=None):
    ap = argparse.ArgumentParser(description=f"New program repository from {TEMPLATE_NAME}.", allow_abbrev=False)
    ap.add_argument("name", help="repository / program name: lowercase kebab-case, e.g. my-tool")
    ap.add_argument("--owner", default=DEFAULT_OWNER)
    ap.add_argument("--method", choices=("copy", "template"), default="copy", help="generation method (default: copy)")
    ap.add_argument(
        "--template-repo",
        "--template",  # earlier spelling, kept so existing command lines keep working
        dest="template_repo",
        metavar="OWNER/REPO",
        default=TEMPLATE_REPO,
        help=f"GitHub source repository (default {TEMPLATE_REPO})",
    )
    ap.add_argument("--create-remote", action="store_true", help="explicitly request creating a GitHub repository")
    ap.add_argument("--private", action="store_true", help="use private visibility with --create-remote (default: public)")
    ap.add_argument("--parent", type=Path, help="directory that will contain the new checkout (default: next to this one)")
    ap.add_argument("--dry-run", action="store_true", help="print the plan and run read-only checks only")
    ap.add_argument("--yes", action="store_true", help="skip the typed confirmation")
    ap.add_argument("--local-only", action="store_true", help="use a local checkout and offline Cargo checks; no GitHub")
    ap.add_argument("--source-dir", "--local-from", type=Path, metavar="DIR", help="clone HEAD of this local checkout")
    ap.add_argument("--skip-checks", action="store_true", help="rename only; no cargo run, no commit")
    a = ap.parse_args(argv)
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return run(a)
    except (Fail, OSError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1


def run(a):
    name = validate_name(a.name)
    template = a.template_repo
    if not REPO_SLUG_RE.fullmatch(template):
        raise Fail(f"invalid --template-repo {template!r}: expected OWNER/REPO")
    target = f"{a.owner}/{name}"
    if "/" in a.owner or not REPO_SLUG_RE.fullmatch(target):
        raise Fail(f"invalid --owner {a.owner!r}: expected a GitHub owner name")
    visibility = "private" if a.private else "public"
    dest = (a.parent or ROOT.parent).resolve() / name
    source_dir = a.source_dir or (ROOT if a.local_only else None)
    from_template = a.method == "template"
    if dest.exists() or dest.is_symlink():
        raise Fail(f"{dest} already exists")
    if a.local_only and a.create_remote:
        raise Fail("--local-only conflicts with --create-remote")
    if a.create_remote and a.skip_checks:
        raise Fail("--create-remote requires the Cargo checks; omit --skip-checks")
    if source_dir is not None:
        if from_template:
            raise Fail("a local source requires --method copy")
        source_dir = source_dir.resolve()
        if dest.is_relative_to(source_dir):
            raise Fail(f"target must be outside the source checkout {source_dir}; use --parent")
        if not (source_dir / ".git").exists():
            raise Fail(f"{source_dir} is not a Git checkout")

    need("git")
    if not (a.skip_checks or a.dry_run):
        need("cargo")
    if from_template or a.create_remote:
        preflight_remote(target if a.create_remote else None, template if from_template else None)
    if from_template and not a.create_remote:
        raise Fail("--method template requires --create-remote; use --method copy for a local repository")

    source = str(source_dir) if source_dir is not None else f"https://github.com/{template}.git"
    create = ["gh", "repo", "create", target, f"--{visibility}"]
    if from_template:
        create[4:4] = ["--template", template]
    else:
        create += ["--source", ".", "--remote", "origin"]
    print(f"Plan for {target} (method: {a.method}) in {dest}")
    if not from_template:
        print(f"  clone {source}, keep LICENSE and initialize fresh Git history with no remote")
    if a.create_remote:
        print("  " + " ".join(create) + ("" if from_template else " (after local checks and commit; sets origin without pushing)"))
    print("  rename crates and binary; run license and Rust guards")
    if not a.skip_checks:
        print("  run fmt, locked clippy and tests, then commit locally; never push")
    if a.dry_run:
        print("\n--dry-run: nothing was created.")
        return 0

    if a.create_remote:
        confirm(a.owner, name, visibility, a.yes)
    dest.mkdir(parents=True)  # Git clone itself accepts a pre-existing empty directory.
    if from_template:
        if sh(create).returncode:
            raise Fail("gh repo create failed; the local destination was reserved but not populated")
        clone_with_retry(target, dest)
    else:
        clone = ["git", "clone", "--no-local", "--depth", "1", "--", source, str(dest)]
        if sh(clone).returncode:
            raise Fail(f"could not clone {source}; inspect {dest} before retrying")
        if (dest / "target").exists() or (dest / "target").is_symlink():
            raise Fail("the source commit contains target/; use a source without committed build outputs")
        shutil.rmtree(dest / ".git", onerror=retry_readonly_unlink)
        if sh(["git", "init", "--template="], cwd=dest).returncode:
            raise Fail(f"could not initialize Git in {dest}")
    edits = rename_tree(dest, name, a.owner, template)
    print(f"renamed: {sum(edits.values())} edits in {len(edits)} files")
    if a.skip_checks:
        print(f"\n--skip-checks: renamed and guards passed; no Cargo checks or commit. Inspect {dest}.")
        return 0
    run_checks(dest, offline=source_dir is not None)
    if sh(["git", "add", "-A"], cwd=dest).returncode or sh(
        ["git", "commit", "-m", f"Start {name}"], cwd=dest
    ).returncode:
        raise Fail(f"checks passed but the commit failed; review `git -C {dest} status`")
    if a.create_remote and not from_template and sh(create, cwd=dest).returncode:
        raise Fail(f"gh repo create failed; the verified local commit remains in {dest}")
    print(f"\nOK: {name} renamed, verified and committed locally in {dest}. Nothing was pushed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
