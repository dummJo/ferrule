"""Tests for scripts/license_policy.py and for the license of this checkout itself.

    python -m unittest discover -s scripts -p "test_*.py"

The first class fails the build if this repository's LICENSE or Cargo manifests drift back to MIT or lose a key
clause. The second proves the checker catches each kind of regression on a temporary copy.
"""

import importlib.util
import re
import shutil
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("license_policy", Path(__file__).with_name("license_policy.py"))
lp = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lp)

# The copyright holder line may be adjusted in a program made from the template, so this file (which is copied into
# such programs) accepts any non-empty holder. The holder of the template itself is asserted in the generator's own
# test, which is not copied.
COPYRIGHT_LINE = re.compile(r"(?m)^Copyright \(c\) \d{4} \S.*$")

MIT_LICENSE = """MIT License

Copyright (c) 2026 dummJo

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction.
"""


class ThisRepository(unittest.TestCase):
    def test_no_policy_violations(self):
        self.assertEqual(lp.problems(lp.ROOT), [])

    def test_license_has_no_mit_text(self):
        text = (lp.ROOT / "LICENSE").read_text(encoding="utf-8")
        self.assertNotIn("MIT License", text)
        self.assertNotIn("Permission is hereby granted", text)
        self.assertTrue(text.startswith(lp.TITLE))
        self.assertRegex(text, COPYRIGHT_LINE)

    def test_cargo_uses_license_file(self):
        ws = (lp.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('license-file = "LICENSE"', ws)
        self.assertNotIn('license = "MIT"', ws)
        self.assertIn("publish = false", ws)
        crates = sorted(lp.ROOT.glob("crates/*/Cargo.toml"))
        self.assertTrue(crates)
        for m in crates:
            self.assertIn("license-file.workspace = true", m.read_text(encoding="utf-8"), m)

    def test_no_email_in_license(self):
        self.assertNotIn("@", (lp.ROOT / "LICENSE").read_text(encoding="utf-8"))


class Regressions(unittest.TestCase):
    """Each mutation of a good copy must be reported."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        shutil.copy(lp.ROOT / "LICENSE", self.root / "LICENSE")
        shutil.copy(lp.ROOT / "Cargo.toml", self.root / "Cargo.toml")
        for m in lp.ROOT.glob("crates/*/Cargo.toml"):
            dest = self.root / m.relative_to(lp.ROOT)
            dest.parent.mkdir(parents=True)
            shutil.copy(m, dest)
        self.assertEqual(lp.problems(self.root), [])

    def edit(self, rel, old, new):
        p = self.root / rel
        text = p.read_text(encoding="utf-8")
        self.assertIn(old, text)
        p.write_text(text.replace(old, new), encoding="utf-8")

    def assertReported(self, fragment):
        found = lp.problems(self.root)
        self.assertTrue(any(fragment in f for f in found), found)

    def test_mit_license_text(self):
        (self.root / "LICENSE").write_text(MIT_LICENSE, encoding="utf-8")
        self.assertReported("MIT License")
        self.assertReported("Permission is hereby granted")

    def test_mit_appended_to_license(self):
        with (self.root / "LICENSE").open("a", encoding="utf-8") as f:
            f.write("\n" + MIT_LICENSE)
        self.assertReported("LICENSE contains MIT text")

    def test_missing_license(self):
        (self.root / "LICENSE").unlink()
        self.assertReported("LICENSE is missing")

    def test_spdx_mit_in_workspace(self):
        self.edit("Cargo.toml", 'license-file = "LICENSE"', 'license = "MIT"')
        self.assertReported('license = "MIT"')
        self.assertReported("needs license-file")

    def test_license_file_removed(self):
        self.edit("Cargo.toml", 'license-file = "LICENSE"\n', "")
        self.assertReported("needs license-file")

    def test_crate_back_to_spdx(self):
        crate = next(self.root.glob("crates/*/Cargo.toml")).relative_to(self.root).as_posix()
        self.edit(crate, "license-file.workspace = true", "license.workspace = true")
        self.assertReported(f"{crate}: needs license-file.workspace = true")

    def test_each_key_clause_required(self):
        lic = self.root / "LICENSE"
        good = lic.read_text(encoding="utf-8")
        norm = " ".join(good.split())
        for what, phrase in lp.KEY_CLAUSES:
            with self.subTest(clause=what):
                lic.write_text(re.sub(re.escape(phrase), "", norm, flags=re.IGNORECASE), encoding="utf-8")
                self.assertReported(f"missing the {what} clause")
        lic.write_text(good, encoding="utf-8")

    def test_other_copyright_holder_still_passes(self):
        # Works whatever holder this checkout has (the file is copied into generated programs).
        lic = self.root / "LICENSE"
        text = lic.read_text(encoding="utf-8")
        other = COPYRIGHT_LINE.sub("Copyright (c) 2027 Contoh Holder Lain. All rights reserved.", text, count=1)
        self.assertIn("Copyright (c) 2027 Contoh Holder Lain.", other)
        lic.write_text(other, encoding="utf-8")
        self.assertRegex(other, COPYRIGHT_LINE)
        self.assertEqual(lp.problems(self.root), [])

    def test_mit_with_other_holder_still_fails(self):
        mit = MIT_LICENSE.replace("2026 dummJo", "2027 Contoh Holder Lain")
        (self.root / "LICENSE").write_text(mit, encoding="utf-8")
        self.assertReported("MIT License")
        self.assertReported("Permission is hereby granted")

    def test_title_required(self):
        self.edit("LICENSE", lp.TITLE, "Some Other License")
        self.assertReported("title")


if __name__ == "__main__":
    unittest.main()
