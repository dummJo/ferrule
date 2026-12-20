"""Tests for scripts/rust_only_guard.py: the repository passes, and each rule fails on a throwaway copy.

    python -m unittest discover -s scripts -p "test_*.py"

No network. Every failing case edits a temporary copy of the root files and `crates/`; this checkout is never changed.
"""

import contextlib
import importlib.util
import io
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("rust_only_guard", Path(__file__).with_name("rust_only_guard.py"))
g = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(g)

COPIED = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-guard-allow.toml")


def copy_program(dest):
    """The files the guard reads, copied from this checkout (no target/, no .git)."""
    for name in COPIED:
        if (g.ROOT / name).is_file():
            shutil.copy2(g.ROOT / name, dest / name)
    shutil.copytree(g.ROOT / "crates", dest / "crates", ignore=shutil.ignore_patterns("target"))


class Base(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        copy_program(self.root)
        self.crate = sorted((self.root / "crates").iterdir())[0]
        self.lib = next(self.root.glob("crates/*/src/*.rs"))

    def write(self, rel, text):
        p = self.root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")
        return p

    def append(self, path, text):
        path = Path(path)
        path.write_text(path.read_text(encoding="utf-8") + text, encoding="utf-8")

    def replace(self, path, old, new):
        path = Path(path)
        text = path.read_text(encoding="utf-8")
        self.assertIn(old, text)
        path.write_text(text.replace(old, new), encoding="utf-8")

    def fails(self, *needles, rule=None):
        """The guard must report a problem that contains every needle (and carries `rule`). Returns all problems."""
        found = g.problems(self.root)
        self.assertTrue(found, "expected a problem, the guard passed")
        joined = "\n".join(found)
        for needle in needles:
            self.assertIn(needle, joined)
        if rule:
            self.assertTrue(any(p.startswith(f"[{rule}]") for p in found), f"no [{rule}] in {found}")
        return found

    def passes(self):
        self.assertEqual(g.problems(self.root), [])


class ThisRepository(Base):
    def test_repository_passes(self):
        self.assertEqual(g.problems(g.ROOT), [])

    def test_copy_used_by_the_tests_passes_too(self):
        self.passes()

    def test_script_exit_code_is_zero_here_and_non_zero_on_a_violation(self):
        run = lambda root: subprocess.run(  # noqa: E731
            [sys.executable, str(Path(g.__file__)), "--root", str(root)], capture_output=True, text=True
        )
        ok = run(g.ROOT)
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertIn("heuristic, not proof", ok.stdout)
        self.write(self.crate.relative_to(self.root) / "src/x.c", "int main(void){return 0;}\n")
        bad = run(self.root)
        self.assertEqual(bad.returncode, 1)
        self.assertIn("FAILED", bad.stdout)
        self.assertIn("x.c", bad.stdout)

    def test_root_that_is_not_a_directory_is_a_usage_error(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            self.assertEqual(g.main(["--root", str(self.root / "missing")]), 2)
        self.assertIn("not a directory", err.getvalue())


class Edition(Base):
    def test_workspace_edition_2021_is_inherited(self):
        self.replace(self.root / "Cargo.toml", 'edition = "2024"', 'edition = "2021"')
        self.fails("edition is '2021'", "2024", rule="edition")

    def test_explicit_crate_edition_2021(self):
        manifest = self.crate / "Cargo.toml"
        self.replace(manifest, "edition.workspace = true", 'edition = "2021"')
        found = self.fails("edition is '2021'", rule="edition")
        self.assertEqual(len(found), 1)

    def test_missing_edition_means_2015_and_fails(self):
        self.replace(self.crate / "Cargo.toml", "edition.workspace = true\n", "")
        self.fails("edition not set", "2015", rule="edition")

    def test_inherited_but_workspace_sets_none(self):
        self.replace(self.root / "Cargo.toml", 'edition = "2024"\n', "")
        self.fails("sets none", rule="edition")

    def test_edition_cannot_be_allowed(self):
        self.replace(self.root / "Cargo.toml", 'edition = "2024"', 'edition = "2021"')
        self.write(g.ALLOW_FILE, '[[allow]]\nrule = "edition"\nmatch = "*"\nreason = "x"\napproved_by = "x"\n')
        self.fails("cannot be allowed", "edition is '2021'")


class Toolchain(Base):
    def test_missing_rust_toolchain_toml(self):
        (self.root / "rust-toolchain.toml").unlink()
        self.fails("rust-toolchain.toml is missing", rule="toolchain")


class Layout(Base):
    def test_missing_crates_dir(self):
        shutil.rmtree(self.root / "crates")
        self.fails("crates/ is missing", rule="layout")

    def test_crate_directory_without_manifest(self):
        (self.root / "crates" / "orphan" / "src").mkdir(parents=True)
        self.fails("crates/orphan/Cargo.toml: crate directory without a Cargo.toml", rule="layout")

    def test_manifest_without_package_table(self):
        self.write("crates/nested/Cargo.toml", "[workspace]\nmembers = []\n")
        self.fails("no [package] table", rule="layout")

    def test_unparsable_manifest_is_reported_not_skipped(self):
        self.write(self.crate.relative_to(self.root) / "Cargo.toml", "[package\n")
        self.fails("cannot read", rule="layout")


class ForeignSource(Base):
    def test_c_file_added(self):
        self.write(self.crate.relative_to(self.root) / "src/native.c", "int f(void){return 1;}\n")
        found = self.fails("native.c", "another language", rule="foreign-source")
        self.assertEqual(len(found), 1)

    def test_other_languages_and_deep_paths(self):
        for name in ("a.cpp", "a.hpp", "a.h", "a.m", "a.py", "a.js", "a.ts", "a.go", "a.java", "a.cs", "a.zig", "A.C", "a.s", "lib.rt"):
            with self.subTest(name):
                p = self.write(self.crate.relative_to(self.root) / "tests/fixtures/deep" / name, "x\n")
                self.fails(name)
                p.unlink()
                self.passes()

    def test_rust_toml_json_md_files_are_fine(self):
        for name in ("a.rs", "a.toml", "a.json", "a.md", "a.txt", "data.bin"):
            self.write(self.crate.relative_to(self.root) / "src" / name, "x\n")
        self.passes()

    def test_python_next_to_the_crates_is_not_inspected(self):
        self.write("scripts/tool.py", "print(1)\n")
        self.write("tools/helper.c", "int x;\n")  # outside crates/: the guard only reads crates/
        self.passes()


class BuildScript(Base):
    def build(self, source):
        return self.write(self.crate.relative_to(self.root) / "build.rs", source)

    def test_cc_crate(self):
        self.build("fn main() {\n    cc::Build::new().file(\"x.c\").compile(\"x\");\n}\n")
        self.fails("build.rs:2", "`cc` crate", rule="build-script")

    def test_cmake_bindgen_cxx_pkg_config(self):
        for src, word in (
            ("cmake::build(\"native\");", "`cmake` crate"),
            ("let b = bindgen::Builder::default();", "bindgen"),
            ("cxx_build::bridge(\"src/main.rs\");", "cxx-build"),
            ("pkg_config::probe_library(\"z\").unwrap();", "discovery"),
        ):
            with self.subTest(src):
                self.build(f"fn main() {{\n    {src}\n}}\n")
                self.fails(word, rule="build-script")

    def test_link_directives(self):
        for line in ('println!("cargo:rustc-link-lib=z");', 'println!("cargo::rustc-link-search=native=/opt");'):
            with self.subTest(line):
                self.build(f"fn main() {{ {line} }}\n")
                self.fails("link native libraries", rule="build-script")

    def test_command_running_a_compiler_interpreter_or_shell(self):
        for program in ("gcc", "clang++", "cl.exe", "C:\\\\tools\\\\python3.12.exe", "/usr/bin/gcc-12", "cmake", "sh", "node"):
            with self.subTest(program):
                self.build(f'use std::process::Command;\nfn main() {{\n    Command::new("{program}").status().unwrap();\n}}\n')
                self.fails("build script runs", rule="build-script")

    def test_command_with_a_program_that_is_not_a_literal(self):
        self.build('fn main() {\n    std::process::Command::new(std::env::var("CC").unwrap()).status().unwrap();\n}\n')
        self.fails("not a string literal", rule="build-script")

    def test_harmless_build_script_passes(self):
        self.build(
            "use std::process::Command;\n"
            "fn main() {\n"
            '    println!("cargo:rerun-if-changed=build.rs");\n'
            '    let _ = Command::new("git").args(["rev-parse", "HEAD"]).output();\n'
            "}\n"
        )
        self.passes()

    def test_mentions_in_comments_do_not_count(self):
        self.build(
            "// we used to call cc::Build here, and cmake::build, and bindgen\n"
            "/* Command::new(\"gcc\")\n   println!(\"cargo:rustc-link-lib=z\") */\n"
            "fn main() {}\n"
        )
        self.passes()

    def test_custom_build_path_in_the_manifest_is_read(self):
        self.replace(self.crate / "Cargo.toml", "[package]\n", '[package]\nbuild = "tools/build_main.rs"\n')
        self.write(self.crate.relative_to(self.root) / "tools/build_main.rs", 'fn main() { cc::Build::new(); }\n')
        self.fails("tools/build_main.rs", "`cc` crate", rule="build-script")

    def test_build_false_disables_the_default_script(self):
        self.replace(self.crate / "Cargo.toml", "[package]\n", "[package]\nbuild = false\n")
        self.build("fn main() { cc::Build::new(); }\n")
        self.passes()


class Dependencies(Base):
    def add(self, table, line, manifest=None):
        path = Path(manifest or self.crate / "Cargo.toml")
        text = path.read_text(encoding="utf-8")
        header = f"[{table}]"
        if header in text:
            text = text.replace(header, f"{header}\n{line}", 1)
        else:
            text += f"\n{header}\n{line}\n"
        path.write_text(text, encoding="utf-8")

    def test_cc_in_build_dependencies(self):
        self.add("build-dependencies", 'cc = "1"')
        self.fails("[build-dependencies] depends on `cc`", rule="dependency")

    def test_sys_crate_in_dependencies(self):
        self.add("dependencies", 'libz-sys = "1"')
        self.fails("`libz-sys`", rule="dependency")

    def test_other_banned_names(self):
        for dep in ("cmake", "bindgen", "cxx", "cxx-build", "pyo3", "pkg-config", "openssl_sys"):
            with self.subTest(dep):
                self.add("dev-dependencies", f'{dep} = "1"')
                self.fails(dep)
                self.replace(self.crate / "Cargo.toml", f'{dep} = "1"\n', "")
                self.passes()

    def test_renamed_dependency_is_seen_through_package_key(self):
        self.add("dependencies", 'harmless = { package = "cc", version = "1" }')
        self.fails("`cc`", rule="dependency")

    def test_target_specific_table(self):
        self.add("target.'cfg(unix)'.dependencies", 'libc-sys = "1"')
        self.fails("target.cfg(unix).dependencies", "`libc-sys`", rule="dependency")

    def test_workspace_dependencies_table(self):
        self.add("workspace.dependencies", 'zstd-sys = "2"', manifest=self.root / "Cargo.toml")
        self.fails("Cargo.toml: [workspace.dependencies] depends on `zstd-sys`", rule="dependency")

    def test_transitive_cc_in_the_lock_file(self):
        self.append(self.root / "Cargo.lock", '\n[[package]]\nname = "cc"\nversion = "1.2.3"\n')
        self.fails("Cargo.lock: contains `cc`", "transitive", rule="dependency")

    def test_pure_rust_sys_crate_in_the_lock_file_is_not_flagged(self):
        # Do not depend on the transitive graph of the generated program.
        self.append(self.root / "Cargo.lock", '\n[[package]]\nname = "windows-sys"\nversion = "0.0.1"\n')
        self.passes()

    def test_ordinary_dependencies_pass(self):
        self.add("dependencies", 'serde = "1"\nlibc = "0.2"\nsyn = "2"')
        self.passes()


class LinksAndExtern(Base):
    def test_links_key(self):
        self.replace(self.crate / "Cargo.toml", "[package]\n", '[package]\nlinks = "z"\n')
        self.fails("links = 'z'", rule="links")

    def test_extern_c_block(self):
        self.append(self.lib, '\nunsafe extern "C" {\n    fn abs(x: i32) -> i32;\n}\n')
        self.fails('extern "C"', rule="extern")

    def test_extern_c_function_and_other_abis(self):
        for abi in ("C", "C-unwind", "system", "stdcall"):
            with self.subTest(abi):
                self.append(self.lib, f'\npub extern "{abi}" fn cb() {{}}\n')
                self.fails(f'extern "{abi}"')
                self.replace(self.lib, f'\npub extern "{abi}" fn cb() {{}}\n', "")
                self.passes()

    def test_extern_rust_abi_passes(self):
        self.append(self.lib, '\npub extern "Rust" fn ok() {}\n')
        self.passes()

    def test_link_attribute(self):
        self.append(self.lib, '\n#[link(name = "z")]\nunsafe extern "Rust" {}\n')
        self.fails("#[link(...)]", rule="extern")

    def test_extern_in_a_comment_does_not_count(self):
        self.append(self.lib, '\n// extern "C" { fn abs(); }\n/* extern "C" fn x() {} */\n')
        self.passes()

    def test_extern_in_tests_and_examples_counts(self):
        self.write(self.crate.relative_to(self.root) / "tests/ffi.rs", 'extern "C" fn cb() {}\n')
        self.fails("tests/ffi.rs", rule="extern")


class Allowlist(Base):
    def allow(self, rule, match, reason="needed", approved="dummJo, recorded in the review"):
        entry = f'\n[[allow]]\nrule = "{rule}"\nmatch = "{match}"\nreason = "{reason}"\napproved_by = "{approved}"\n'
        path = self.root / g.ALLOW_FILE
        path.write_text((path.read_text(encoding="utf-8") if path.is_file() else "") + entry, encoding="utf-8")

    def c_file(self, name="native.c"):
        rel = self.crate.relative_to(self.root).as_posix() + "/src/" + name
        self.write(rel, "int f(void){return 1;}\n")
        return rel

    def test_entry_allows_exactly_that_finding(self):
        rel = self.c_file()
        self.fails(rel)
        self.allow("foreign-source", rel)
        self.passes()

    def test_wildcard_entry(self):
        self.c_file("a.c")
        self.c_file("b.c")
        self.allow("foreign-source", "crates/*/src/*.c")
        self.passes()

    def test_entry_does_not_cover_a_second_file(self):
        rel = self.c_file("a.c")
        other = self.c_file("b.c")
        self.allow("foreign-source", rel)
        self.fails(other)

    def test_entry_is_bound_to_its_rule(self):
        rel = self.c_file()
        self.allow("extern", rel)
        found = self.fails("matches nothing")  # the entry is unused, and the .c file is still reported
        self.assertTrue(any(rel in p and "another language" in p for p in found))

    def test_dependency_entry_covers_manifest_and_lock(self):
        self.append(self.root / "Cargo.lock", '\n[[package]]\nname = "cc"\nversion = "1.2.3"\n')
        manifest = self.crate / "Cargo.toml"
        self.replace(manifest, "[dependencies]\n", '[dependencies]\ncc = "1"\n')
        self.fails("`cc`")
        self.allow("dependency", "cc")
        self.passes()

    def test_unused_entry_is_an_error(self):
        self.allow("dependency", "libz-sys")
        self.fails("matches nothing", "libz-sys", rule="allowlist")

    def test_entry_without_reason_or_approval_is_an_error(self):
        rel = self.c_file()
        (self.root / g.ALLOW_FILE).write_text(f'[[allow]]\nrule = "foreign-source"\nmatch = "{rel}"\n', encoding="utf-8")
        found = self.fails("reason", "approved_by", rule="allowlist")
        self.assertTrue(any(rel in p and "another language" in p for p in found))  # not allowed by a broken entry

    def test_entry_with_blank_reason_is_an_error(self):
        rel = self.c_file()
        self.allow("foreign-source", rel, reason="   ")
        self.fails("reason", rule="allowlist")

    def test_unknown_rule_is_an_error(self):
        self.allow("everything", "*")
        self.fails("cannot be allowed", rule="allowlist")

    def test_wrong_allowlist_type_is_an_error(self):
        self.write(g.ALLOW_FILE, 'allow = true\n')
        self.fails("use [[allow]] tables", rule="allowlist")

    def test_unparsable_allowlist_is_an_error(self):
        (self.root / g.ALLOW_FILE).write_text("[[allow\n", encoding="utf-8")
        self.fails("cannot read", rule="layout")

    def test_missing_allowlist_file_means_nothing_is_allowed(self):
        (self.root / g.ALLOW_FILE).unlink(missing_ok=True)
        self.passes()
        rel = self.c_file()
        self.fails(rel)


if __name__ == "__main__":
    unittest.main()
