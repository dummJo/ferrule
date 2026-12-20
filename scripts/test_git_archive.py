"""Verify the committed source archive independently of working tree edits."""

import io
import os
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IGNORED = (".github", "AGENTS.md", "CLAUDE.md", "upstream.json")


class SourceArchive(unittest.TestCase):
    @unittest.skipUnless(shutil.which("cargo"), "cargo is not on PATH")
    def test_archive_builds(self):
        """Slow: export HEAD and build only the extracted source."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            extracted = base / "extracted"
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=ROOT, env=env)

            tracked = git("ls-tree", "--name-only", "HEAD").decode().splitlines()
            with tarfile.open(fileobj=io.BytesIO(git("archive", "HEAD"))) as archive:
                archive.extractall(extracted, filter="data")
            for name in IGNORED:
                self.assertIn(name, tracked)
                self.assertFalse((extracted / name).exists(), name)
            for name in ("LICENSE", "README.md", "SECURITY.md", "Cargo.toml", "Cargo.lock"):
                self.assertEqual((extracted / name).read_bytes(), git("show", f"HEAD:{name}"), name)
            self.assertTrue((extracted / "crates").is_dir())
            result = subprocess.run(
                ["cargo", "build", "--locked"], cwd=extracted, capture_output=True, text=True,
                env={**env, "CARGO_TARGET_DIR": str(base / "target")},
            )
            self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
