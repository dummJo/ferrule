#!/usr/bin/env python3
"""Build and check a native release package locally. Nothing is published."""

import argparse
import getpass
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
SYMBOL_LIKE = re.compile(rb"(?:[A-Za-z_][A-Za-z0-9_]*::)+[A-Za-z_][A-Za-z0-9_]*")


def cargo_package(root):
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=root
    ))
    if Path(meta["workspace_root"]).resolve() != root:
        raise ValueError("--root must name the Cargo workspace")
    owners = [p for p in meta["packages"] if any("bin" in t["kind"] for t in p["targets"])]
    if len(owners) != 1:
        raise ValueError("expected one workspace package with binary targets")
    package = owners[0]
    version = subprocess.check_output(["rustc", "-vV"], cwd=root, text=True)
    host = next(line.removeprefix("host: ") for line in version.splitlines() if line.startswith("host: "))
    release = Path(meta["target_directory"]) / "release"
    suffix = ".exe" if "windows" in host else ""
    names = [t["name"] + suffix for t in package["targets"] if "bin" in t["kind"]]
    archive = f"{package['name']}-{package['version']}-{host}.zip"
    return archive, {name: release / name for name in names}


def machine_paths(root):
    home = Path.home()
    cargo = os.environ.get("CARGO_HOME") or home / ".cargo"
    return {
        "home": str(home),
        "username": getpass.getuser(),
        "workspace": str(root),
        "cargo_home": str((root / cargo).resolve()),
        "sysroot": subprocess.check_output(["rustc", "--print", "sysroot"], cwd=root, text=True).strip(),
    }


def build_env(paths):
    env = os.environ.copy()
    flags = []
    # rustc matches literal prefixes, last match first. Cover both Windows spellings.
    replacements = {"workspace": "/workspace", "cargo_home": "/cargo", "sysroot": "/toolchain"}
    for key in sorted(replacements, key=lambda k: len(paths[k])):
        path = paths[key]
        for prefix in sorted({path, path.replace("\\", "/")}):
            flags.append(f"--remap-path-prefix={prefix}={replacements[key]}")
    encoded = "CARGO_ENCODED_RUSTFLAGS"
    if encoded in env or any(len(flag.split()) != 1 for flag in flags):
        previous = env.get(encoded, "\x1f".join(env.get("RUSTFLAGS", "").split()))
        env[encoded] = "\x1f".join(filter(None, [previous, *flags]))
    else:
        env["RUSTFLAGS"] = " ".join([env.get("RUSTFLAGS", ""), *flags]).strip()
    return env


def build(root, binaries, paths):
    # Check Cargo's actual outputs rather than picking up a stale host build.
    messages = subprocess.check_output(
        ["cargo", "build", "--release", "--locked", "--message-format=json-render-diagnostics"],
        cwd=root, env=build_env(paths),
    )
    built = {
        Path(m["executable"]) for m in map(json.loads, messages.splitlines())
        if m.get("executable") and "bin" in m["target"]["kind"]
    }
    if built != set(binaries.values()):
        raise ValueError("built executables differ from the expected native release targets")


def check_names(names, allowed, denied):
    if len(allowed) != len({n.casefold() for n in allowed}):
        raise ValueError("duplicate package path")
    for name in names:
        if any(not re.fullmatch(r"[A-Za-z0-9_+.-]+", p) or p.endswith(".") for p in name.split("/")):
            raise ValueError(f"invalid package path: {name!r}")
        path = PurePosixPath(name.casefold())
        if any(p.match(rule.casefold()) for p in (path, *path.parents) for rule in denied):
            raise ValueError(f"denied package path: {name}")
        if name not in allowed:
            raise ValueError(f"outside the allowlist: {name}")
    if set(names) != set(allowed):
        raise ValueError("missing package path")


def machine_counts(data, paths):
    folded = data.lower().replace(b"\\", b"/")
    return {
        key: sum(folded.count(value.replace("\\", "/").encode(codec).lower())
                 for codec in ("utf-8", "utf-16le"))
        for key, value in paths.items()
    }


def account_reference(text, username):
    # Account names can also be ordinary words in prose or compiler metadata. Check identity and path contexts.
    user = re.escape(username)
    return re.search(
        rf"""(?im)(?:^|[\\/@=:'"~`]|[^\w](?:user(?:name)?|login|account|owner|by)\s+)[ \t]*{user}(?!\w)"""
        rf"|(?<!\w){user}(?=[@\\/])", text
    )


def scan_file(name, source, data, binary, paths, scan):
    counts = machine_counts(data, paths)
    if binary:
        siblings = [p.suffix.lower() for p in source.parent.iterdir()]
        print(f"{name}: bytes={len(data)}", *(f"{k}={v}" for k, v in counts.items()),
              f"symbol_like={len(SYMBOL_LIKE.findall(data))}",
              *(f"{ext}={siblings.count(ext.lower())}" for ext in (".pdb", ".dSYM", ".debug")))
    elif b"\0" in data:
        raise ValueError(f"{name}: expected UTF-8 text")
    text = data.decode("utf-8", errors="replace" if binary else "strict")
    views = [text]
    if binary:
        # Embedded wide strings need not start at an even file offset.
        views.extend(data[offset:].decode("utf-16le", errors="replace") for offset in (0, 1))
    if any(re.search(rule, view) for view in views for rule in scan["patterns"]):
        raise ValueError(f"{name}: blocked content pattern")
    for key in scan["machine"]:
        if key == "username" and not any(account_reference(view, paths[key]) for view in views):
            continue
        if counts[key]:
            raise ValueError(f"{name}: local {key} found")


def stage_files(stage, sources, binaries, paths, scan):
    hashes = {}
    for name, source in sources.items():
        if source.resolve(strict=True) != source or not source.is_file():
            raise ValueError(f"{name}: expected a regular file without links")
        data = source.read_bytes()
        scan_file(name, source, data, name in binaries, paths, scan)
        hashes[name] = hashlib.sha256(data).hexdigest()
        dest = stage / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
    return hashes


def checked_payload(stage, allowed, denied, hashes):
    files = {}
    directories = {p.as_posix() for name in allowed for p in PurePosixPath(name).parents}
    pending = [stage]
    while pending:
        for entry in pending.pop().iterdir():
            name = entry.relative_to(stage).as_posix()
            if entry.resolve(strict=True) != entry:
                raise ValueError(f"link in staging: {name}")
            if entry.is_dir() and name in directories:
                pending.append(entry)
            elif entry.is_file():
                files[name] = entry
            else:
                raise ValueError(f"unexpected staging entry: {name}")
    check_names(files, allowed, denied)
    payload = {}
    for name in sorted(files):
        data = files[name].read_bytes()
        if hashlib.sha256(data).hexdigest() != hashes[name]:
            raise ValueError(f"{name}: changed after scanning")
        payload[name] = data
    return payload


def write_package(out, archive, payload, binaries, hashes):
    out.mkdir(parents=True, exist_ok=True)
    outputs = ("contents.json", "SHA256SUMS", archive)
    if any(p.name not in outputs or p.is_symlink() or not p.is_file() for p in out.iterdir()):
        raise ValueError("unexpected entry in the release output directory")
    with tempfile.TemporaryDirectory(dir=out) as temp:
        bundle = Path(temp)
        with zipfile.ZipFile(bundle / archive, "w") as zf:
            for name, data in payload.items():
                info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
                info.create_system = 3
                info.external_attr = (0o100755 if name in binaries else 0o100644) << 16
                zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)
        rows = [{"path": n, "size": len(data), "sha256": hashes[n]} for n, data in payload.items()]
        (bundle / "contents.json").write_bytes((json.dumps(rows, indent=2) + "\n").encode())
        sums = ""
        for name in (archive, "contents.json"):
            digest = hashlib.sha256((bundle / name).read_bytes()).hexdigest()
            sums += f"{digest}  {name}\n"
        (bundle / "SHA256SUMS").write_bytes(sums.encode())
        for name in outputs:
            (bundle / name).replace(out / name)
    print(f"Wrote {archive} ({len(payload)} files), contents.json and SHA256SUMS")


def package(root, out, skip_build):
    manifest = tomllib.loads((root / "dist/release-manifest.toml").read_text(encoding="utf-8"))
    allow, denied, scan = manifest["allow"], manifest["deny"]["patterns"], manifest["scan"]
    if allow["binaries"] != "from-cargo-metadata" or not all((allow["files"], denied, scan["patterns"], scan["machine"])):
        raise ValueError("incomplete release policy")
    archive, binaries = cargo_package(root)
    paths = machine_paths(root)
    allowed = [*binaries, *allow["files"]]
    sources = {**binaries, **{name: root / name for name in allow["files"]}}
    check_names(sources, allowed, denied)
    if not skip_build:
        build(root, binaries, paths)
    with tempfile.TemporaryDirectory() as temp:
        stage = Path(temp).resolve()
        hashes = stage_files(stage, sources, binaries, paths, scan)
        payload = checked_payload(stage, allowed, denied, hashes)
    write_package(out, archive, payload, binaries, hashes)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="Cargo workspace")
    parser.add_argument("--out", type=Path, help="output directory (default: dist-out in the workspace)")
    parser.add_argument("--skip-build", action="store_true", help="check an existing native release build")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        package(root, args.out or root / "dist-out", args.skip_build)
    except (OSError, ValueError, KeyError, TypeError, re.error, subprocess.CalledProcessError) as exc:
        print(f"package refused: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
