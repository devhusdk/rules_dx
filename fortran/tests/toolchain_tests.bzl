"""Fortran pin and lock hub tests."""

load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "load_tests")
load("//fortran/private/lock:hub.bzl", "fpm_problems", fpm_build_file = "build_file")
load("//fortran/private/toolchain:pins.bzl", "FLANG", "FLANG_RT")

visibility("private")

_PACKAGE = {"deps": ["stdlib"], "extra": {"fpm_source_dir": "lib/core"}, "name": "app"}

def _checks():
    return [
        expect_contains("fpm packages link their locked dependencies", fpm_build_file(_PACKAGE), 'deps = ["//stdlib"]'),
        expect_contains("fpm packages compile their library source directory", fpm_build_file(_PACKAGE), 'source_dir = "lib/core"'),
        expect_equal("a lock with source directories has no problems", fpm_problems({"packages": [_PACKAGE]}), []),
        expect_equal(
            "a lock from before the source directories names the command that rewrites it",
            fpm_problems({"packages": [{"name": "app"}]}),
            ["package app has no record of its source directory: run `dx generate --apply`"],
        ),
        expect_equal("the Flang headers come from the flang-rt release", FLANG["version"], FLANG_RT["version"]),
    ]

fortran_metadata_tests = load_tests(_checks)
