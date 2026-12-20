"""Tests for scripts/new-from-starter.py. No network, no GitHub: the GitHub flow uses a recording fake.

    python -m unittest discover -s scripts -p "test_*.py"

Set STARTER_E2E=1 to check and package a renamed copy offline (needs cached Cargo dependencies).
"""

import contextlib
import importlib.util
import io
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location("new_from_starter", Path(__file__).with_name("new-from-starter.py"))
n = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(n)


def copy_fixture(src, dest):
    # Local packaging output and editor state are absent from a fresh clone.
    ignore = shutil.ignore_patterns(*n.SKIP_DIRS, "dist-out", ".serena")
    shutil.copytree(src, dest, dirs_exist_ok=True, ignore=ignore)


class Names(unittest.TestCase):
    def test_valid(self):
        for name in ("my-tool", "a", "tool2", "a-b-c"):
            self.assertEqual(n.validate_name(name), name)

    def test_invalid(self):
        for name in ("", "My-Tool", "9tool", "a--b", "-a", "a-", "a_b", "a b", "a/b", "x" * 41, "starter", "rust-starter", n.TEMPLATE_NAME, "test"):
            with self.assertRaises(n.Fail, msg=name):
                n.validate_name(name)

    def test_derive(self):
        self.assertEqual(
            n.derive("my-tool"),
            {"name": "my-tool", "core": "my-tool-core", "cli": "my-tool-cli", "core_ident": "my_tool_core"},
        )


class Rename(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dest = Path(self.tmp.name) / "my-tool"
        copy_fixture(n.ROOT, self.dest)
        self.edits = n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)

    def read(self, rel):
        return (self.dest / rel).read_text(encoding="utf-8")

    def test_crates_and_binary_renamed(self):
        self.assertTrue((self.dest / "crates/my-tool-core/Cargo.toml").is_file())
        self.assertTrue((self.dest / "crates/my-tool-cli/Cargo.toml").is_file())
        self.assertFalse((self.dest / "crates/starter-core").exists())
        cli = self.read("crates/my-tool-cli/Cargo.toml")
        self.assertIn('name = "my-tool-cli"', cli)
        self.assertIn('name = "my-tool"\npath = "src/main.rs"', cli)
        self.assertIn("my-tool-core.workspace = true", cli)
        self.assertIn('my-tool-core = { path = "crates/my-tool-core" }', self.read("Cargo.toml"))

    def test_use_paths_and_tests(self):
        self.assertIn("my_tool_core::greet", self.read("crates/my-tool-cli/src/main.rs"))
        self.assertIn("CARGO_BIN_EXE_my-tool", self.read("crates/my-tool-cli/tests/cli.rs"))

    def test_lock_and_repository(self):
        lock = self.read("Cargo.lock")
        self.assertIn('name = "my-tool-core"', lock)
        self.assertIn('name = "my-tool-cli"', lock)
        self.assertIn(f"https://github.com/{n.DEFAULT_OWNER}/my-tool", self.read("Cargo.toml"))

    def test_template_only_files_removed_and_no_leftovers(self):
        for rel in n.TEMPLATE_ONLY:
            self.assertFalse((self.dest / rel).exists(), rel)
        self.assertEqual(n.leftovers(self.dest), [])

    def test_readme_generated_and_lf_only(self):
        self.assertTrue(self.read("README.md").startswith("# my-tool\n"))
        for p in n.text_files(self.dest):
            self.assertNotIn(b"\r", p.read_bytes(), p.name)

    def test_rename_refuses_a_link_to_a_file_outside_the_checkout(self):
        dest = Path(self.tmp.name) / "with-link"
        copy_fixture(n.ROOT, dest)
        sentinel = self.dest / "notes.txt"
        sentinel.write_text("keep me", encoding="utf-8")
        readme = dest / "README.md"
        readme.unlink()
        try:
            readme.symlink_to(sentinel)
        except (NotImplementedError, OSError) as exc:
            self.skipTest(f"cannot create symlinks on this host: {exc}")
        with self.assertRaisesRegex(n.Fail, "symbolic link.*README.md"):
            n.rename_tree(dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep me")

    def test_ferrule_site_is_not_carried_into_programs(self):
        dest = Path(self.tmp.name) / "with-site"
        copy_fixture(n.ROOT, dest)
        site = dest / "docs/site"
        site.mkdir(exist_ok=True)
        (site / "index.html").write_text("Ferrule site", encoding="utf-8")
        n.rename_tree(dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        self.assertFalse(site.exists())

    def test_upstream_tooling_survives(self):
        self.assertTrue((self.dest / "scripts/check_upstream.py").is_file())
        self.assertTrue((self.dest / "upstream.json").is_file())

    def test_proprietary_license_kept(self):
        self.assertEqual(self.read("LICENSE"), (n.ROOT / "LICENSE").read_text(encoding="utf-8"))
        self.assertTrue(self.read("LICENSE").startswith(n.license_policy.TITLE))
        self.assertNotIn("MIT License", self.read("LICENSE"))
        self.assertRegex(self.read("LICENSE"), r"(?m)^Copyright \(c\) \d{4} \S.*$")
        self.assertTrue((self.dest / "scripts/license_policy.py").is_file())
        self.assertTrue((self.dest / "scripts/test_license_policy.py").is_file())
        self.assertEqual(n.license_policy.problems(self.dest), [])
        self.assertIn("Proprietary", self.read("README.md"))

    def test_template_itself_keeps_its_holder(self):
        # Only the template is pinned to this holder; generated programs may adjust the line (see LicenseRegression).
        text = (n.ROOT / "LICENSE").read_text(encoding="utf-8")
        self.assertIn("Copyright (c) 2026 dummJo. All rights reserved.", text)

    def test_cargo_uses_license_file(self):
        ws = self.read("Cargo.toml")
        self.assertIn('license-file = "LICENSE"', ws)
        self.assertNotIn('license = "MIT"', ws)
        for crate in ("my-tool-core", "my-tool-cli"):
            self.assertIn("license-file.workspace = true", self.read(f"crates/{crate}/Cargo.toml"))

    def test_distribution_doc_kept_without_template_section(self):
        doc = self.read("docs/DISTRIBUTION.md")
        self.assertIn("can still be analyzed and reverse engineered", doc)
        self.assertNotIn("template-only", doc)
        self.assertNotIn("Template button", doc)
        self.assertNotIn("Public repository access (Ferrule)", doc)

    def test_template_branding_is_not_carried_into_programs(self):
        self.assertFalse((self.dest / "assets").exists())
        for rel in ("assets/ferrule.svg", "docs/BRANDING.md", "scripts/test_brand_assets.py", "scripts/test_readme.py"):
            self.assertFalse((self.dest / rel).exists(), rel)
        brand = n.TEMPLATE_NAME.lower()
        hits = [
            p.relative_to(self.dest).as_posix()
            for p in n.text_files(self.dest)
            if p.name != "README.md" and brand in p.read_text(encoding="utf-8").lower()
        ]
        self.assertEqual(hits, [])

    def test_provenance_is_kept_and_template_authorship_checks_are_dropped(self):
        self.assertEqual(self.read("NOTICE"), (n.ROOT / "NOTICE").read_text(encoding="utf-8"))
        sources = sorted(p for p in self.dest.rglob("*.rs") if "target" not in p.relative_to(self.dest).parts)
        self.assertGreaterEqual(len(sources), 3)
        for path in sources:
            first = path.read_text(encoding="utf-8").split("\n", 1)[0]
            self.assertRegex(first, r"^// Copyright \(c\) \d{4} \S+ / DummVinci\. All rights reserved\. See LICENSE and NOTICE\.$")
        for rel in ("scripts/test_authorship.py", "docs/AUTHENTICITY.md"):
            self.assertFalse((self.dest / rel).exists(), rel)

    def test_template_slug_becomes_the_new_slug_everywhere(self):
        ua = self.read("scripts/check_upstream.py")
        self.assertIn(f"my-tool-upstream-check (https://github.com/{n.DEFAULT_OWNER}/my-tool)", ua)
        self.assertNotIn(n.TEMPLATE_REPO, ua)
        self.assertNotIn(n.TEMPLATE_REPO, self.read("Cargo.toml"))

    def test_fork_slug_from_template_repo_option_is_replaced_too(self):
        fork = "acme/forked-template"
        dest = Path(self.tmp.name) / "from-fork"
        copy_fixture(n.ROOT, dest)
        cargo = dest / "Cargo.toml"
        cargo.write_bytes(cargo.read_bytes().replace(n.TEMPLATE_REPO.encode(), fork.encode()))
        n.rename_tree(dest, "from-fork", "acme", fork)
        self.assertIn("https://github.com/acme/from-fork", cargo.read_text(encoding="utf-8"))
        self.assertNotIn(fork, cargo.read_text(encoding="utf-8"))


class TemplateArt(unittest.TestCase):
    """The README illustrations belong to the template: removed from programs, and nothing else goes with them."""

    def test_every_template_illustration_is_listed_for_removal(self):
        # Fails when someone adds assets/art/new.svg to the template without listing it, which would leak it into programs.
        on_disk = sorted(p.relative_to(n.ROOT).as_posix() for p in (n.ROOT / "assets").rglob("*") if p.is_file())
        self.assertGreaterEqual(len(n.TEMPLATE_ART), 8)
        self.assertEqual([rel for rel in on_disk if rel not in n.TEMPLATE_ONLY], [])
        for rel in n.TEMPLATE_ART:
            self.assertTrue((n.ROOT / rel).is_file(), rel)

    def test_generated_program_has_no_illustration_and_no_empty_folders(self):
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "my-tool"
            copy_fixture(n.ROOT, dest)
            n.rename_tree(dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
            self.assertEqual(sorted(p.name for p in dest.rglob("*.svg")), [])
            self.assertFalse((dest / "assets").exists())

    def test_unrelated_assets_survive_generation(self):
        keep = ("assets/logo-mine.svg", "assets/art/custom.svg", "assets/fonts/a.txt", "docs/diagram.svg")
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "my-tool"
            copy_fixture(n.ROOT, dest)
            for rel in keep:
                (dest / rel).parent.mkdir(parents=True, exist_ok=True)
                (dest / rel).write_bytes(b"<svg/>\n")
            n.rename_tree(dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
            for rel in keep:
                self.assertEqual((dest / rel).read_bytes(), b"<svg/>\n", rel)
            for rel in n.TEMPLATE_ART + ["assets/ferrule.svg"]:
                self.assertFalse((dest / rel).exists(), rel)


class TemplateRepoConstant(unittest.TestCase):
    """The template slug lives in one constant; nothing else in the scripts or tests spells it out."""

    def test_constant_is_a_valid_slug_and_names_the_template(self):
        self.assertRegex(n.TEMPLATE_REPO, r"^[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9._-]+$")
        self.assertEqual(n.TEMPLATE_REPO, f"{n.TEMPLATE_OWNER}/{n.TEMPLATE_NAME}")
        self.assertEqual(n.DEFAULT_OWNER, n.TEMPLATE_OWNER)

    def test_slug_is_not_spelled_out_in_other_tests(self):
        for p in Path(__file__).parent.glob("test_*.py"):
            self.assertNotIn(n.TEMPLATE_REPO, p.read_text(encoding="utf-8"), p.name)

    def test_old_name_is_still_refused_as_a_program_name(self):
        for name in sorted(n.LEGACY_TEMPLATE_NAMES):
            with self.assertRaises(n.Fail):
                n.validate_name(name)

    def test_template_files_name_the_same_repository(self):
        cargo = (n.ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertIn(f'repository = "https://github.com/{n.TEMPLATE_REPO}"', cargo)
        ua = (n.ROOT / "scripts" / "check_upstream.py").read_text(encoding="utf-8")
        self.assertIn(f"{n.TEMPLATE_NAME}-upstream-check (https://github.com/{n.TEMPLATE_REPO})", ua)


class LicenseRegression(unittest.TestCase):
    """The rename must refuse a tree that slid back to MIT."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dest = Path(self.tmp.name) / "my-tool"
        copy_fixture(n.ROOT, self.dest)

    def rename_fails(self):
        with self.assertRaises(n.Fail) as ctx:
            n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        self.assertIn("license policy violated", str(ctx.exception))
        return str(ctx.exception)

    def test_other_copyright_holder_is_accepted(self):
        lic = self.dest / "LICENSE"
        text = lic.read_text(encoding="utf-8")
        self.assertIn("Copyright (c) 2026 dummJo.", text)
        lic.write_text(text.replace("Copyright (c) 2026 dummJo.", "Copyright (c) 2027 Contoh Holder Lain."), encoding="utf-8")
        n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)  # must not raise
        self.assertEqual(n.license_policy.problems(self.dest), [])

    def test_mit_license_text_detected(self):
        (self.dest / "LICENSE").write_bytes(b"MIT License\n\nPermission is hereby granted, free of charge, ...\n")
        msg = self.rename_fails()
        self.assertIn("MIT License", msg)

    def test_spdx_mit_in_cargo_detected(self):
        ws = self.dest / "Cargo.toml"
        ws.write_bytes(ws.read_bytes().replace(b'license-file = "LICENSE"', b'license = "MIT"'))
        msg = self.rename_fails()
        self.assertIn('license = "MIT"', msg)


class RustOnlyRegression(unittest.TestCase):
    """The generator runs scripts/rust_only_guard.py after the rename and stops when it fails."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.parent = Path(self.tmp.name)
        self.dest = self.parent / "my-tool"
        copy_fixture(n.ROOT, self.dest)

    def crate(self):
        return sorted((self.dest / "crates").iterdir())[0]

    def test_guard_and_its_files_are_kept_in_the_program_and_pass(self):
        n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        for rel in ("scripts/rust_only_guard.py", "scripts/test_rust_only_guard.py", "rust-guard-allow.toml", "docs/LANGUAGE-POLICY.md"):
            self.assertTrue((self.dest / rel).is_file(), rel)
        self.assertEqual(n.rust_only_guard.problems(self.dest), [])
        readme = (self.dest / "README.md").read_text(encoding="utf-8")
        self.assertIn("python scripts/rust_only_guard.py", readme)
        self.assertIn("docs/LANGUAGE-POLICY.md", readme)
        policy = (self.dest / "docs/LANGUAGE-POLICY.md").read_text(encoding="utf-8")
        self.assertNotIn("template-only", policy)

    def test_foreign_source_stops_the_rename(self):
        (self.crate() / "src" / "native.c").write_text("int f(void){return 1;}\n", encoding="utf-8")
        with self.assertRaises(n.Fail) as ctx:
            n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        self.assertIn("rust-only guard failed", str(ctx.exception))
        self.assertIn("native.c", str(ctx.exception))

    def test_cc_dependency_stops_the_rename(self):
        manifest = self.crate() / "Cargo.toml"
        manifest.write_text(manifest.read_text(encoding="utf-8") + '\n[build-dependencies]\ncc = "1"\n', encoding="utf-8")
        with self.assertRaises(n.Fail) as ctx:
            n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        self.assertIn("depends on `cc`", str(ctx.exception))

    def test_guard_is_called_with_the_renamed_tree(self):
        with mock.patch.object(n.rust_only_guard, "problems", return_value=[]) as guard:
            n.rename_tree(self.dest, "my-tool", n.DEFAULT_OWNER, n.TEMPLATE_REPO)
        guard.assert_called_once_with(self.dest)
        self.assertTrue((self.dest / "crates/my-tool-core").is_dir())  # the rename had happened when the guard ran



class Flow(unittest.TestCase):
    """The GitHub flow with a fake `sh`: checks ordering and that nothing is created without consent."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.parent = Path(self.tmp.name)
        self.cmds = []
        self.is_template = "true"
        self.target_exists = False
        self.after_clone = None  # called with the fresh clone, to plant something in it
        for target, kw in (
            ("sh", {"side_effect": self.fake_sh}),
            ("need", {}),
            ("run_checks", {}),
        ):
            p = mock.patch.object(n, target, **kw)
            p.start()
            self.addCleanup(p.stop)

    def fake_sh(self, cmd, cwd=None, capture=False):
        self.cmds.append(list(cmd))
        done = lambda rc=0, out="", err="": subprocess.CompletedProcess(cmd, rc, out, err)  # noqa: E731
        if cmd[:3] == ["gh", "repo", "view"]:
            if "isTemplate" in cmd:
                return done(out=self.is_template + "\n")
            return done() if self.target_exists else done(1, err="GraphQL: Could not resolve to a Repository")
        if cmd[:2] == ["git", "clone"] or cmd[:3] == ["gh", "repo", "clone"]:
            dest = Path(cmd[-1])
            copy_fixture(n.ROOT, dest)
            (dest / ".git").mkdir()
            if self.after_clone:
                self.after_clone(dest)
        return done()

    def main(self, *args, tty=False):
        argv = ["my-tool", "--parent", str(self.parent), *args]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), mock.patch("sys.stdin.isatty", return_value=tty):
            rc = n.main(argv)
        return rc, out.getvalue(), err.getvalue()

    def verbs(self):
        return [" ".join(c[:3]) for c in self.cmds]

    def test_default_plan_copies_remote_without_gh(self):
        rc, out, err = self.main("--dry-run")
        self.assertEqual(rc, 0, err)
        self.assertIn("(method: copy)", out)
        self.assertIn(f"https://github.com/{n.TEMPLATE_REPO}.git", out)
        self.assertFalse(any(c[0] == "gh" for c in self.cmds))

    def test_dry_run_creates_nothing(self):
        rc, out, _ = self.main("--dry-run")
        self.assertEqual(rc, 0)
        self.assertNotIn("gh repo create", self.verbs())
        self.assertNotIn("gh repo clone", self.verbs())
        self.assertIn("nothing was created", out)
        self.assertFalse((self.parent / "my-tool").exists())

    def test_copy_yes_does_not_request_a_remote(self):
        self.is_template = "false"
        rc, _, err = self.main("--yes")
        self.assertEqual(rc, 0, err)
        self.assertFalse(any(c[0] == "gh" for c in self.cmds))
        self.assertIn("git init --template=", self.verbs())

    def test_copy_remote_is_attached_after_local_commit(self):
        rc, _, err = self.main("--create-remote", "--yes")
        self.assertEqual(rc, 0, err)
        order = self.verbs()
        create = self.cmds[order.index("gh repo create")]
        n.sh.assert_any_call(create, cwd=self.parent / "my-tool")
        self.assertEqual(create, ["gh", "repo", "create", f"{n.DEFAULT_OWNER}/my-tool", "--public", "--source", ".", "--remote", "origin"])
        self.assertLess(order.index("git commit -m"), order.index("gh repo create"))
        self.assertFalse(any("isTemplate" in c or "push" in c for c in self.cmds))

    def test_template_enabled_still_requires_explicit_remote_creation(self):
        rc, _, err = self.main("--method", "template", "--yes")
        self.assertEqual(rc, 1)
        self.assertIn("requires --create-remote", err)
        self.assertNotIn("gh repo create", self.verbs())

    def test_local_only_blocks_template_without_gh(self):
        rc, _, err = self.main("--local-only", "--method", "template")
        self.assertEqual(rc, 1)
        self.assertIn("requires --method copy", err)
        self.assertEqual(self.cmds, [])

    def test_local_only_blocks_remote_creation(self):
        rc, _, err = self.main("--local-only", "--create-remote", "--yes")
        self.assertEqual(rc, 1)
        self.assertIn("conflicts with --create-remote", err)
        self.assertEqual(self.cmds, [])

    def test_no_consent_no_create(self):
        rc, _, err = self.main("--create-remote")  # not a tty and no --yes
        self.assertEqual(rc, 1)
        self.assertIn("--yes", err)
        self.assertNotIn("gh repo create", self.verbs())

    def test_wrong_typed_confirmation_no_create(self):
        with mock.patch("builtins.input", return_value="nope"):
            rc, _, err = self.main("--create-remote", tty=True)
        self.assertEqual(rc, 1)
        self.assertIn("did not match", err)
        self.assertNotIn("gh repo create", self.verbs())

    def test_typed_confirmation_proceeds(self):
        with mock.patch("builtins.input", return_value=f"{n.DEFAULT_OWNER}/my-tool"):
            rc, _, _ = self.main("--create-remote", tty=True)
        self.assertEqual(rc, 0)
        self.assertIn("gh repo create", self.verbs())

    def test_yes_flow_order_and_arguments(self):
        rc, out, err = self.main("--method", "template", "--create-remote", "--yes")
        self.assertEqual(rc, 0, err)
        create = next(c for c in self.cmds if c[:3] == ["gh", "repo", "create"])
        self.assertEqual(create, ["gh", "repo", "create", f"{n.DEFAULT_OWNER}/my-tool", "--template", n.TEMPLATE_REPO, "--public"])
        order = self.verbs()
        self.assertLess(order.index("gh repo view"), order.index("gh repo create"))
        self.assertLess(order.index("gh repo create"), order.index("gh repo clone"))
        self.assertLess(order.index("gh repo clone"), order.index("git add -A"))
        self.assertTrue((self.parent / "my-tool/crates/my-tool-core").is_dir())
        self.assertNotIn("push", [c[1] for c in self.cmds if c[0] == "git"])
        self.assertIn("git commit -m", order)

    def test_private_flag(self):
        self.main("--create-remote", "--yes", "--private")
        create = next(c for c in self.cmds if c[:3] == ["gh", "repo", "create"])
        self.assertIn("--private", create)
        self.assertNotIn("--public", create)

    def test_existing_repo_blocks_create(self):
        self.target_exists = True
        rc, _, err = self.main("--create-remote", "--yes")
        self.assertEqual(rc, 1)
        self.assertIn("already exists", err)
        self.assertNotIn("gh repo create", self.verbs())

    def test_template_flag_missing_blocks_create(self):
        self.is_template = "false"
        for args in ((), ("--dry-run",)):
            rc, _, err = self.main("--method", "template", *args)
            self.assertEqual(rc, 1)
            self.assertIn("not marked as a template", err)
            self.assertIn("--method copy", err)
            self.assertNotIn("gh repo create", self.verbs())

    def test_failed_checks_mean_no_commit(self):
        with mock.patch.object(n, "run_checks", side_effect=n.Fail("clippy failed")):
            rc, _, err = self.main("--yes")
        self.assertEqual(rc, 1)
        self.assertNotIn("git commit", self.verbs())

    def test_failed_rust_only_guard_means_no_checks_and_no_commit(self):
        def plant(dest):
            (sorted((dest / "crates").iterdir())[0] / "src" / "native.c").write_text("int f;\n", encoding="utf-8")

        self.after_clone = plant
        with mock.patch.object(n, "run_checks") as checks:
            rc, _, err = self.main("--yes")
        self.assertEqual(rc, 1)
        self.assertIn("rust-only guard failed", err)
        self.assertIn("native.c", err)
        checks.assert_not_called()
        self.assertNotIn("git add -A", self.verbs())
        self.assertNotIn("git commit -m", self.verbs())
        self.assertNotIn("push", [c[1] for c in self.cmds if c[0] == "git"])

    def test_passing_guard_runs_before_checks_and_commit(self):
        order = []
        real = n.rust_only_guard.problems
        with mock.patch.object(n.rust_only_guard, "problems", side_effect=lambda r: order.append("guard") or real(r)), mock.patch.object(
            n, "run_checks", side_effect=lambda d, **kw: order.append("checks")
        ):
            rc, _, err = self.main("--yes")
        self.assertEqual(rc, 0, err)
        self.assertEqual(order[-2:], ["guard", "checks"])
        self.assertLess(self.verbs().index("git clone --no-local"), self.verbs().index("git commit -m"))

    def test_default_template_repo_is_used_and_shown_in_the_plan(self):
        rc, out, _ = self.main("--method", "template", "--create-remote", "--dry-run")
        self.assertEqual(rc, 0)
        self.assertIn(f"gh repo create {n.DEFAULT_OWNER}/my-tool --template {n.TEMPLATE_REPO} --public", out)
        view = next(c for c in self.cmds if c[:3] == ["gh", "repo", "view"] and "isTemplate" in c)
        self.assertEqual(view[3], n.TEMPLATE_REPO)

    def test_template_repo_option_overrides_the_default(self):
        other = "acme/other-template"
        rc, _, err = self.main("--method", "template", "--create-remote", "--yes", "--template-repo", other)
        self.assertEqual(rc, 0, err)
        create = next(c for c in self.cmds if c[:3] == ["gh", "repo", "create"])
        self.assertEqual(create[create.index("--template") + 1], other)
        view = next(c for c in self.cmds if c[:3] == ["gh", "repo", "view"] and "isTemplate" in c)
        self.assertEqual(view[3], other)

    def test_earlier_template_option_spelling_still_works(self):
        other = "acme/other-template"
        rc, _, err = self.main("--method", "template", "--create-remote", "--yes", "--template", other)
        self.assertEqual(rc, 0, err)
        create = next(c for c in self.cmds if c[:3] == ["gh", "repo", "create"])
        self.assertEqual(create[create.index("--template") + 1], other)

    def test_malformed_template_repo_runs_nothing(self):
        for bad in ("ferrule", "a/b/c", "a b/c", "/x", "x/"):
            self.cmds.clear()
            rc, _, err = self.main("--yes", "--template-repo", bad)
            self.assertEqual((rc, self.cmds), (1, []), bad)
            self.assertIn("--template-repo", err)

    def test_existing_checkout_folder_is_never_touched(self):
        mine = self.parent / "my-tool"
        mine.mkdir()
        (mine / "notes.txt").write_text("keep me", encoding="utf-8")
        for args in (("--yes",), ("--dry-run",)):
            self.cmds.clear()
            rc, out, err = self.main(*args)
            self.assertNotIn("gh repo create", self.verbs())
            self.assertNotIn("gh repo clone", self.verbs())
            self.assertIn("already exists", err + out)
            self.assertEqual(sorted(p.name for p in mine.iterdir()), ["notes.txt"])
            self.assertEqual((mine / "notes.txt").read_text(encoding="utf-8"), "keep me")

    def test_local_trial_refuses_an_existing_folder_and_leaves_it_alone(self):
        mine = self.parent / "my-tool"
        mine.mkdir()
        (mine / "notes.txt").write_text("keep me", encoding="utf-8")
        rc, _, err = self.main("--local-only", "--source-dir", str(n.ROOT))
        self.assertEqual(rc, 1)
        self.assertIn("already exists", err)
        self.assertEqual(sorted(p.name for p in mine.iterdir()), ["notes.txt"])

    def test_invalid_name_runs_nothing(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = n.main(["Bad Name", "--yes", "--parent", str(self.parent)])
        self.assertEqual((rc, self.cmds), (1, []))


@unittest.skipUnless(os.environ.get("STARTER_E2E"), "set STARTER_E2E=1 to run cargo on a renamed copy")
class EndToEnd(unittest.TestCase):
    def test_default_copy_checks_and_packages_committed_head_offline(self):
        def git(repo, *args):
            return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()

        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            source = tmp / "source"
            git(n.ROOT, "clone", "--quiet", "--no-local", str(n.ROOT), str(source))
            head = git(source, "rev-parse", "HEAD")
            origin = git(source, "remote", "get-url", "origin")
            tracked = source / "AGENTS.md"
            committed = tracked.read_bytes()
            staged = committed + b"\nsource-only staged edit\n"
            tracked.write_bytes(staged)
            git(source, "add", "AGENTS.md")
            tracked.write_bytes(staged + b"source-only unstaged edit\n")
            (source / "untracked.txt").write_text("source-only untracked file", encoding="utf-8")
            (source / "target").mkdir()
            (source / "target/source-sentinel").write_text("source-only build output", encoding="utf-8")
            status = git(source, "status", "--porcelain", "--ignored")
            target = tmp / "e2e-demo"
            target.mkdir()
            sentinel = target / "keep.txt"
            sentinel.write_text("do not overwrite", encoding="utf-8")
            argv = [target.name, "--local-only", "--source-dir", str(source), "--parent", str(tmp)]
            with contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(n.main(argv), 1)
            self.assertIn("already exists", err.getvalue())
            self.assertEqual(list(target.iterdir()), [sentinel])
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "do not overwrite")
            sentinel.unlink()
            target.rmdir()

            real_sh = n.sh
            identity = {
                f"GIT_{role}_{field}": value
                for role in ("AUTHOR", "COMMITTER")
                for field, value in (("NAME", "Ferrule E2E"), ("EMAIL", "ferrule@example.invalid"))
            }
            offline = {
                **identity,
                "CARGO_NET_OFFLINE": "true",
                "GIT_ALLOW_PROTOCOL": "file",
                "CARGO_TARGET_DIR": str(tmp / "cargo-target"),
            }
            with mock.patch.dict(os.environ, offline), mock.patch.object(n, "sh", wraps=real_sh) as commands:
                self.assertEqual(n.main(argv), 0)
            for call in commands.call_args_list:
                self.assertNotEqual(call.args[0][0], "gh")
            self.assertEqual(git(target, "rev-list", "--count", "HEAD"), "1")
            self.assertNotEqual(git(target, "rev-parse", "HEAD"), head)
            self.assertEqual(git(target, "remote"), "")
            self.assertEqual(git(target, "status", "--porcelain"), "")
            self.assertEqual(git(target, "ls-files", "target"), "")
            self.assertEqual((target / "LICENSE").read_bytes(), (source / "LICENSE").read_bytes())
            self.assertNotIn(b"source-only", (target / "AGENTS.md").read_bytes())
            self.assertFalse((target / "untracked.txt").exists())
            self.assertFalse((target / "target").exists())
            self.assertTrue((target / "crates/e2e-demo-cli").is_dir())
            self.assertEqual(git(source, "rev-parse", "HEAD"), head)
            self.assertEqual(git(source, "remote", "get-url", "origin"), origin)
            self.assertEqual(git(source, "status", "--porcelain", "--ignored"), status)
            self.assertEqual(tracked.read_bytes(), staged + b"source-only unstaged edit\n")
            self.assertEqual(git(source, "show", ":AGENTS.md"), staged.decode().strip())
            self.assertEqual((source / "untracked.txt").read_text(encoding="utf-8"), "source-only untracked file")
            self.assertEqual((source / "target/source-sentinel").read_text(encoding="utf-8"), "source-only build output")

            license_file = target / "LICENSE"
            holder = b"Copyright (c) 2027 Example Holder."
            license_file.write_bytes(license_file.read_bytes().replace(b"Copyright (c) 2026 dummJo.", holder, 1))
            self.assertIn(holder, license_file.read_bytes())

            out = tmp / "release"
            for script, args in (
                ("license_policy.py", []),
                ("test_license_policy.py", []),
                ("rust_only_guard.py", []),
                ("package_release.py", ["--out", str(out)]),
            ):
                subprocess.run([sys.executable, f"scripts/{script}", *args], cwd=target, env=os.environ | offline, check=True)
            packages = list(out.glob("*.zip"))
            self.assertEqual(len(packages), 1)
            self.assertTrue(packages[0].name.startswith(f"{target.name}-cli-"))
            manifest = tomllib.loads((target / "dist/release-manifest.toml").read_text(encoding="utf-8"))
            binary = target.name + (".exe" if os.name == "nt" else "")
            with zipfile.ZipFile(packages[0]) as archive:
                members = archive.namelist()
                self.assertCountEqual(members, [binary, *manifest["allow"]["files"]])
                self.assertIn(holder, archive.read("LICENSE"))
                extracted = Path(archive.extract(binary, tmp / "extracted"))
            extracted.chmod(0o755)
            result = subprocess.run([str(extracted), "--help"], text=True, capture_output=True, check=True)
            self.assertIn(f"Usage: {binary} <NAME>", result.stdout)
            print(f"ZIP members: {', '.join(sorted(members))}\n{result.stdout}", flush=True)


if __name__ == "__main__":
    unittest.main()