"""Unit tests of how the deno extension reads a deno.lock."""

load("@bazel_skylib//lib:partial.bzl", "partial")
load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("//javascript/private/deno:lock.bzl", "lock_entries", "manifest_entries")

visibility(["//..."])

def _entries_test(ctx):
    env = unittest.begin(ctx)
    entries = lock_entries({
        "jsr": {"@std/assert@1.0.19": {"integrity": "aa"}},
        "redirects": {"https://deno.land/x/a": "https://deno.land/x/a@1"},
        "remote": {"https://deno.land/x/a@1/mod.ts": "bb"},
        "version": "5",
    })
    asserts.equals(env, None, entries.error)
    asserts.equals(env, [("std", "assert", "1.0.19", "aa")], [(p.scope, p.package, p.version, p.sha256) for p in entries.jsr])
    asserts.equals(env, [("https://deno.land/x/a@1/mod.ts", "bb")], entries.remote)
    asserts.equals(env, [("https://deno.land/x/a", "https://deno.land/x/a@1")], entries.redirects)
    return unittest.end(env)

_REJECTED = {
    "old version": ({"version": "3"}, "deno.lock version 3"),
    "no version": ({}, "deno.lock version None"),
    "npm": ({"npm": {"chalk@5.0.0": {}}, "version": "5"}, "chalk@5.0.0"),
    "file url": ({"remote": {"file:///etc/passwd": "aa"}, "version": "5"}, "not an http or https URL"),
}

def _rejected_test(ctx):
    env = unittest.begin(ctx)
    for case, (lock, message) in _REJECTED.items():
        asserts.true(env, message in (lock_entries(lock).error or ""), case)
    return unittest.end(env)

def _manifest_test(ctx):
    env = unittest.begin(ctx)
    asserts.equals(
        env,
        [("base/a.ts", "aa"), ("base/b/c.ts", "bb")],
        manifest_entries("base", {"manifest": {"/b/c.ts": {"checksum": "sha256-bb"}, "/a.ts": {"checksum": "sha256-aa"}}}),
    )
    return unittest.end(env)

_entries_unit_test = unittest.make(_entries_test)
_rejected_unit_test = unittest.make(_rejected_test)
_manifest_unit_test = unittest.make(_manifest_test)

def deno_lock_tests(name):
    """Declares the tests of lock_entries and manifest_entries."""
    unittest.suite(name, *[partial.make(rule, size = "small") for rule in [_entries_unit_test, _rejected_unit_test, _manifest_unit_test]])
