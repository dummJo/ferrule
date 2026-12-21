"""Check the packaging boundary and exercise a real release after extraction."""

import contextlib
import getpass
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile
from pathlib import Path
from unittest import mock

import package_release as release

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "dist/release-manifest.toml"
POLICY = tomllib.loads(MANIFEST.read_text(encoding="utf-8"))


class CandidateGuards(unittest.TestCase):
    def setUp(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(tmp).resolve()
        self.out = self.root / "out"
        self.manifest = self.root / "dist/release-manifest.toml"
        self.manifest.parent.mkdir()
        shutil.copyfile(MANIFEST, self.manifest)
        for name in POLICY["allow"]["files"]:
            dest = self.root / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, dest)

        # Only the toolchain probes are simulated. Use a different target name in every tree.
        metadata = {
            "workspace_root": str(self.root),
            "target_directory": str(self.root / "target"),
            "packages": [{
                "name": self.root.name + "-cli", "version": "2.0.1",
                "targets": [{"kind": ["bin"], "name": self.root.name}],
            }],
        }
        probes = {
            ("cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"): json.dumps(metadata),
            ("rustc", "-vV"): "host: test-host",
            ("rustc", "--print", "sysroot"): str(self.root / "toolchain"),
        }
        self.enterContext(mock.patch.object(
            subprocess, "check_output", side_effect=lambda cmd, **kwargs: probes[tuple(cmd)]
        ))
        self.archive, binaries = release.cargo_package(self.root)
        self.binary, = binaries.values()
        self.binary.parent.mkdir(parents=True)
        self.binary.write_bytes(b"\x00\xff\x01")

    def invoke(self):
        errors = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(errors):
            status = release.main(["--skip-build", "--root", str(self.root), "--out", str(self.out)])
        return status, errors.getvalue()

    def refused(self, reason):
        status, error = self.invoke()
        self.assertNotEqual(status, 0)
        self.assertIn(reason, error)
        self.assertFalse(self.out.exists())
        self.assertEqual(list(self.root.rglob("*.zip")), [])

    def test_clean_tree_is_repeatable_and_build_side_files_are_not_candidates(self):
        self.binary.with_suffix(".pdb").write_bytes(b"debug data")
        self.assertEqual(self.invoke(), (0, ""))
        first = {p.name: p.read_bytes() for p in self.out.iterdir()}
        with zipfile.ZipFile(self.out / self.archive) as zf:
            self.assertEqual(zf.namelist(), sorted([*POLICY["allow"]["files"], self.binary.name]))
        self.assertEqual(self.invoke(), (0, ""))
        self.assertEqual(first, {p.name: p.read_bytes() for p in self.out.iterdir()})

    def test_unexpected_staged_files_stop_the_command(self):
        stage_files = release.stage_files
        for stray, reason in (("extra.pdb", "denied"), (".env", "denied"), ("notes.txt", "outside the allowlist")):
            def inject(stage, *args):
                hashes = stage_files(stage, *args)
                (stage / stray).write_bytes(b"unlisted")
                return hashes

            with self.subTest(stray=stray), mock.patch.object(release, "stage_files", inject):
                self.refused(reason)

    def test_changed_bytes_after_scanning_stop_the_command(self):
        stage_files = release.stage_files

        def change(stage, *args):
            hashes = stage_files(stage, *args)
            (stage / self.binary.name).write_bytes(b"changed")
            return hashes

        with mock.patch.object(release, "stage_files", change):
            self.refused("changed after scanning")

    def test_denylist_wins_even_over_explicit_candidates(self):
        original = self.manifest.read_text(encoding="utf-8")
        for name in ("extra.PDB", ".env.local", "a.dSYM/Contents/info", "fixtures/private-1/log", "docs/.git/config"):
            with self.subTest(name=name):
                self.manifest.write_text(original.replace("files = [", f'files = ["{name}",'), encoding="utf-8")
                self.refused("denied package path")

    def test_unsafe_or_duplicate_names(self):
        for name in ("../other", "/other", "a//b", "C:other", "docs\\other", "readme.md"):
            with self.subTest(name=name):
                original = MANIFEST.read_text(encoding="utf-8")
                version = original.replace("files = [", f"files = [{json.dumps(name)},")
                self.manifest.write_text(version, encoding="utf-8")
                self.refused("package path")

    def test_blocked_content_at_end_of_document(self):
        cases = {
            "key": "-----BEGIN RSA PRIVATE KEY-----\nfake\n-----END RSA PRIVATE KEY-----",
            "token": "ghp_" + "fixture",
            "fine-grained token": "github_pat_" + "fixture",
            "access key": "AKIA" + "A0" * 8,
            "assignment": "Password \t= example",
            "home": Path.home().as_posix(),
            "account": "login: " + getpass.getuser(),
        }
        for label, text in cases.items():
            with self.subTest(label=label):
                (self.root / "docs/PERMISSION.md").write_bytes(b"x" * 131072 + b"\n" + text.encode())
                self.refused("local" if label in ("home", "account") else "blocked content pattern")

    def test_binary_wide_token(self):
        self.binary.write_bytes(b"\xff" + "ghp_fixture".encode("utf-16le"))
        self.refused("blocked content pattern")

    def test_binary_machine_path(self):
        for encoding in ("utf-8", "utf-16le"):
            with self.subTest(encoding=encoding):
                self.binary.write_bytes(b"\0\xff" + str(Path.home()).encode(encoding) + b"\0")
                self.refused("local home")

    def test_binary_compiler_comment_is_not_flagged_as_username(self):
        self.binary.write_bytes(b"\0GCC: (Ubuntu 11.4.0-1ubuntu1~22.04.3) 11.4.0\0")
        with mock.patch.object(getpass, "getuser", return_value="ubuntu"):
            self.assertEqual(self.invoke(), (0, ""))

    def test_binary_username_in_path_is_refused(self):
        for encoding in ("utf-8", "utf-16le"):
            with self.subTest(encoding=encoding), mock.patch.object(getpass, "getuser", return_value="ubuntu"):
                self.binary.write_bytes(b"\0\xff" + r"C:\Users\ubuntu\src".encode(encoding) + b"\0")
                self.refused("local username")

    def test_flags_preserve_spaces_and_existing_options(self):
        paths = release.machine_paths(self.root)
        paths["workspace"] = str(self.root / "with spaces")
        with mock.patch.dict(os.environ, {"RUSTFLAGS": "-D warnings"}, clear=True):
            flags = release.build_env(paths)["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
        self.assertEqual(flags[:2], ["-D", "warnings"])
        for key in ("workspace", "cargo_home", "sysroot"):
            self.assertTrue(any(f.startswith(f"--remap-path-prefix={paths[key]}=") for f in flags))


class RealPackage(unittest.TestCase):
    @unittest.skipUnless(shutil.which("cargo"), "cargo is not on PATH")
    def test_extracted_release(self):
        """Slow: compile in an empty target directory, verify the ZIP and run its extracted CLI."""
        base = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        out, extracted = base / "out", base / "extracted"
        env = {**os.environ, "CARGO_TARGET_DIR": str(base / "target")}
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=ROOT, env=env
        ))
        targets = {
            t["name"] + (".exe" if os.name == "nt" else ""): p
            for p in meta["packages"] for t in p["targets"] if "bin" in t["kind"]
        }
        self.assertTrue(targets)
        package = next(iter(targets.values()))
        rustc = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
        host = re.search(r"(?m)^host: (.+)$", rustc).group(1)
        archive = f"{package['name']}-{package['version']}-{host}.zip"
        result = subprocess.run(
            [sys.executable, str(ROOT / "scripts/package_release.py"), "--root", str(ROOT), "--out", str(out)],
            cwd=base, env=env, text=True, capture_output=True,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual({p.name for p in out.iterdir()}, {archive, "contents.json", "SHA256SUMS"})
        checksums = (out / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
        self.assertCountEqual(checksums, [
            f"{hashlib.sha256((out / name).read_bytes()).hexdigest()}  {name}" for name in (archive, "contents.json")
        ])

        documents = POLICY["allow"]["files"]
        self.assertCountEqual(documents, ["LICENSE", "NOTICE", "README.md", "SECURITY.md", "docs/PROTECTION.md", "docs/PERMISSION.md"])
        expected = sorted([*documents, *targets])
        with zipfile.ZipFile(out / archive) as zf:
            self.assertEqual(zf.namelist(), expected)
            zf.extractall(extracted)
            for info in zf.infolist():
                self.assertEqual(info.date_time, (1980, 1, 1, 0, 0, 0))
                mode = info.external_attr >> 16 & 0o777
                self.assertEqual(mode, 0o755 if info.filename in targets else 0o644)
                if os.name != "nt":  # zipfile does not restore Unix execute bits.
                    (extracted / info.filename).chmod(mode)

        index = []
        for name in expected:
            data = (extracted / name).read_bytes()
            original = (base / "target/release" if name in targets else ROOT) / name
            self.assertEqual(hashlib.sha256(data).digest(), hashlib.sha256(original.read_bytes()).digest(), name)
            self.assertNotIn(Path.home().as_posix().encode().lower(), data.lower().replace(b"\\", b"/"))
            for pattern in POLICY["scan"]["patterns"]:
                self.assertIsNone(re.search(pattern.encode(), data), name)
            index.append({"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()})
        self.assertEqual(json.loads((out / "contents.json").read_bytes()), index)

        for name, owner in targets.items():
            def run(arg):
                return subprocess.run([str(extracted / name), arg], cwd=extracted, capture_output=True, text=True)

            help_text = run("--help")
            self.assertEqual(help_text.returncode, 0, help_text.stderr)
            self.assertIn("usage:", help_text.stdout.lower())
            if "--version" in help_text.stdout:
                version = run("--version")
                self.assertEqual(version.returncode, 0, version.stderr)
                self.assertIn(owner["version"], version.stdout)
            wrong = run("--not-an-option")
            self.assertNotEqual(wrong.returncode, 0)
            self.assertIn("usage:", wrong.stderr.lower())
            greeting = run("Jo")
            self.assertEqual(greeting.returncode, 0, greeting.stderr)
            self.assertEqual(greeting.stdout.strip(), "Hello, Jo!")


if __name__ == "__main__":
    unittest.main()
