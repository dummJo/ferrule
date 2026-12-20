"""Tests for scripts/check_upstream.py. Offline: every network call is faked.

    python -m unittest discover -s scripts -p "test_*.py"
"""

import http.client
import importlib.util
import io
import json
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

SPEC = importlib.util.spec_from_file_location("check_upstream", Path(__file__).with_name("check_upstream.py"))
cu = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cu)

TOOL = {
    "repo": "owner/tool",
    "kind": "crates",
    "crate": "tool",
    "pinned": "1.0.0",
    "license": "MIT",
    "install": "cargo install tool",
    "local_cmd": None,
}
CRATE_DOC = {
    "crate": {"max_stable_version": "1.0.0", "newest_version": "1.0.0", "repository": "https://github.com/Owner/tool"},
    "versions": [{"num": "1.0.0", "license": "MIT"}],
}
GH_DOC = {"full_name": "owner/tool", "archived": False, "fork": False, "license": {"spdx_id": "MIT"}}


def fake_fetch(crate=None, gh=None, gh_error=None):
    """Fetch stub: crates.io returns `crate`, GitHub returns `gh` or raises `gh_error`."""

    def fetch(url, token=None):
        if "api.github.com" in url:
            if gh_error:
                raise gh_error
            return gh if gh is not None else GH_DOC
        return crate if crate is not None else CRATE_DOC

    return fetch


def http_error(code, headers=None):
    return urllib.error.HTTPError("https://api.github.com/x", code, "boom", headers or {}, None)


class Versions(unittest.TestCase):
    def test_vkey_ignores_build_and_prerelease(self):
        self.assertEqual(cu.vkey("1.0.0+5"), cu.vkey("1.0.0"))
        self.assertEqual(cu.vkey("2.1.0-rc.1"), (2, 1, 0))
        self.assertGreater(cu.vkey("1.10.0"), cu.vkey("1.9.9"))

    def test_repo_slug(self):
        for url in (
            "https://github.com/Morluto/rea",
            "git+https://github.com/morluto/rea.git",
            "git@github.com:morluto/rea.git",
            "https://github.com/morluto/rea/",
            "https://github.com/morluto/rea#readme",
        ):
            self.assertEqual(cu.repo_slug(url), "morluto/rea", url)
        self.assertIsNone(cu.repo_slug("https://example.com/x"))
        self.assertIsNone(cu.repo_slug(None))


class Get(unittest.TestCase):
    def run_get(self, side_effect, token=None):
        sleeps = []
        with mock.patch.object(cu.urllib.request, "urlopen", side_effect=side_effect) as m:
            try:
                cu.get("https://api.github.com/x", token, sleep=sleeps.append)
            except cu.LookupFailed as e:
                return e, m.call_count, sleeps
        self.fail("expected LookupFailed")

    def test_long_rate_limit_is_reported_not_waited(self):
        far = str(int(cu.time.time()) + 3000)
        err, calls, sleeps = self.run_get([http_error(403, {"X-RateLimit-Remaining": "0", "X-RateLimit-Reset": far})])
        self.assertIn("rate limited", str(err))
        self.assertIn("no GitHub token", str(err))
        self.assertEqual((calls, sleeps), (1, []))

    def test_short_rate_limit_is_retried(self):
        ok = mock.MagicMock()
        ok.__enter__.return_value = io.BytesIO(b'{"a": 1}')
        effects = [http_error(429, {"Retry-After": "3"}), ok]
        sleeps = []
        with mock.patch.object(cu.urllib.request, "urlopen", side_effect=effects):
            self.assertEqual(cu.get("https://x.test/", sleep=sleeps.append), {"a": 1})
        self.assertEqual(sleeps, [3])

    def test_plain_403_is_not_retried(self):
        err, calls, _ = self.run_get([http_error(403)])
        self.assertEqual(calls, 1)
        self.assertNotIn("rate limited", str(err))

    def test_non_urlerror_network_errors_are_caught(self):
        for exc in (TimeoutError("timed out"), ConnectionResetError("reset"), http.client.IncompleteRead(b"x")):
            err, calls, _ = self.run_get([exc] * cu.MAX_ATTEMPTS)
            self.assertEqual(calls, cu.MAX_ATTEMPTS, type(exc).__name__)
            self.assertIn(type(exc).__name__, str(err))

    def test_server_error_then_success(self):
        ok = mock.MagicMock()
        ok.__enter__.return_value = io.BytesIO(b"{}")
        with mock.patch.object(cu.urllib.request, "urlopen", side_effect=[http_error(502), ok]):
            self.assertEqual(cu.get("https://x.test/", sleep=lambda s: None), {})


class Check(unittest.TestCase):
    def check(self, tool=TOOL, **kw):
        return cu.check("tool", tool, None, local=False, fetch=fake_fetch(**kw))

    def test_clean_is_ok(self):
        r = self.check()
        self.assertEqual((cu.state(r), r["problems"], r["errors"]), ("OK", [], []))

    def test_github_failure_is_unknown_not_check(self):
        r = self.check(gh_error=cu.LookupFailed("api.github.com: HTTP 403 rate limit exceeded"))
        self.assertEqual(cu.state(r), "UNKNOWN")
        self.assertEqual(r["problems"], [])
        self.assertEqual(r["latest"], "1.0.0")  # registry data survives the GitHub failure
        self.assertEqual(cu.exit_code([r]), cu.EXIT_UNKNOWN)

    def test_registry_failure_is_unknown(self):
        def fetch(url, token=None):
            raise cu.LookupFailed("crates.io: HTTP 503")

        r = cu.check("tool", TOOL, None, local=False, fetch=fetch)
        self.assertEqual((cu.state(r), "latest" in r), ("UNKNOWN", False))

    def test_malformed_response_is_unknown(self):
        r = self.check(crate={"nope": 1})
        self.assertEqual(cu.state(r), "UNKNOWN")

    def test_newer_version_is_check_even_when_github_is_down(self):
        crate = json.loads(json.dumps(CRATE_DOC))
        crate["crate"]["max_stable_version"] = "1.1.0"
        r = self.check(crate=crate, gh_error=cu.LookupFailed("x"))
        self.assertEqual((cu.state(r), r["kinds"]), ("CHECK", [cu.NEWER]))
        self.assertEqual(cu.exit_code([r]), cu.EXIT_CHECK)

    def test_identity_problems(self):
        for gh, text in (
            ({**GH_DOC, "archived": True}, "archived"),
            ({**GH_DOC, "fork": True}, "fork"),
            ({**GH_DOC, "full_name": "other/tool"}, "moved or renamed"),
            ({**GH_DOC, "license": {"spdx_id": "GPL-3.0"}}, "license changed"),
        ):
            r = self.check(gh=gh)
            self.assertEqual((cu.state(r), r["kinds"]), ("CHECK", [cu.IDENTITY]), text)
            self.assertIn(text, r["problems"][0])

    def test_registry_repository_mismatch(self):
        crate = json.loads(json.dumps(CRATE_DOC))
        crate["crate"]["repository"] = "https://github.com/evil/tool"
        r = self.check(crate=crate)
        self.assertEqual(r["kinds"], [cu.IDENTITY])

    def test_registry_license_checked_when_github_is_down(self):
        crate = json.loads(json.dumps(CRATE_DOC))
        crate["versions"][0]["license"] = "GPL-3.0"
        r = self.check(crate=crate, gh_error=cu.LookupFailed("x"))
        self.assertEqual(r["kinds"], [cu.IDENTITY])

    def test_local_not_installed_is_a_note_not_a_problem(self):
        t = dict(TOOL, local_cmd=["tool", "--version"])
        r = cu.check("tool", t, None, fetch=fake_fetch(), probe_installed=lambda _t: "not installed")
        self.assertEqual((cu.state(r), r["problems"]), ("OK", []))
        self.assertTrue(r["notes"])

    def test_local_older_is_check_and_no_local_skips_it(self):
        t = dict(TOOL, local_cmd=["tool", "--version"])
        probe = lambda _t: "0.9.0"  # noqa: E731
        self.assertEqual(cu.check("tool", t, None, fetch=fake_fetch(), probe_installed=probe)["kinds"], [cu.LOCAL])
        r = cu.check("tool", t, None, local=False, fetch=fake_fetch(), probe_installed=probe)
        self.assertEqual(cu.state(r), "OK")


class Bump(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        patcher = mock.patch.object(cu, "PIN_FILE", Path(self.tmp.name) / "upstream.json")
        patcher.start()
        self.addCleanup(patcher.stop)
        self.pins = {"tools": {"tool": dict(TOOL)}}

    def result(self, **kw):
        return cu.check("tool", TOOL, None, local=False, fetch=fake_fetch(**kw))

    def newer(self):
        crate = json.loads(json.dumps(CRATE_DOC))
        crate["crate"]["max_stable_version"] = "1.1.0"
        return crate

    def test_bump_newer_only_succeeds_and_writes_lf(self):
        msg, code = cu.bump(self.pins, [self.result(crate=self.newer())], "tool", force=False)
        self.assertEqual(code, cu.EXIT_OK, msg)
        raw = cu.PIN_FILE.read_bytes()
        self.assertNotIn(b"\r", raw)
        self.assertEqual(json.loads(raw)["tools"]["tool"]["pinned"], "1.1.0")

    def test_bump_refused_on_identity_problem_unless_forced(self):
        r = self.result(crate=self.newer(), gh={**GH_DOC, "archived": True})
        msg, code = cu.bump(self.pins, [r], "tool", force=False)
        self.assertEqual(code, cu.EXIT_CHECK)
        self.assertFalse(cu.PIN_FILE.exists())
        _, code = cu.bump(self.pins, [r], "tool", force=True)
        self.assertEqual(code, cu.EXIT_OK)

    def test_bump_refused_when_github_unverified(self):
        r = self.result(crate=self.newer(), gh_error=cu.LookupFailed("rate limited"))
        msg, code = cu.bump(self.pins, [r], "tool", force=False)
        self.assertEqual(code, cu.EXIT_CHECK)
        self.assertIn("unverified", msg)

    def test_bump_unknown_name(self):
        self.assertEqual(cu.bump(self.pins, [], "nope", force=False)[1], cu.EXIT_USAGE)


class Main(unittest.TestCase):
    def test_bad_usage_is_not_exit_2(self):
        with self.assertRaises(SystemExit) as cm, mock.patch("sys.stderr", new=io.StringIO()):
            cu.main(["--nope"])
        self.assertEqual(cm.exception.code, cu.EXIT_USAGE)


class PinFile(unittest.TestCase):
    """upstream.json may only hold what check_upstream.py can evaluate without a false finding."""

    def test_every_pin_is_a_registry_package_with_a_version(self):
        pins = json.loads((cu.ROOT / "upstream.json").read_text(encoding="utf-8"))["tools"]
        self.assertTrue(pins)
        for name, t in pins.items():
            self.assertIn(t.get("kind"), ("crates", "npm"), f"{name}: kind {t.get('kind')!r} is not supported by check_upstream.py")
            self.assertTrue(t["npm" if t["kind"] == "npm" else "crate"], f"{name}: no registry package name")
            self.assertTrue(cu.vkey(t["pinned"]), f"{name}: pinned must be a version")


if __name__ == "__main__":
    unittest.main()
