"""Fortran pin and lock hub tests."""

load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//fortran/private/lock:hub.bzl", "fpm_problems", fpm_build_file = "build_file")
load("//fortran/private/toolchain:pins.bzl", "FLANG_RT", "FLANG_VERSION")
load("//fortran/private/toolchain:repos.bzl", "flang_rt_sources")
load("//fortran/private/toolchain:toolchain.bzl", "target_flags")

visibility("private")

_PACKAGE = {"deps": ["stdlib"], "extra": {"fpm_source_dir": "lib/core"}, "name": "app"}

_SOURCE = {"sha256": "llvm", "strip_prefix": "llvm-project", "urls": ["https://a.test/llvm.tar.zst"]}

_ARCHIVE_URLS = ["https://a.test/flang-rt.tar.gz"]

_LINKED = {"extra": {"fpm_libs": ["blas", "hdf5"], "fpm_source_dir": "src"}, "name": "solver"}

def _archive(inputs_sha256):
    return struct(inputs_sha256 = inputs_sha256, sha256 = "archive", urls = _ARCHIVE_URLS)

def _checks():
    return [
        expect_equal(
            "flang-rt comes from the prebuilt archive of the pinned sources",
            flang_rt_sources(_SOURCE, _archive("llvm")),
            struct(sha256 = "archive", strip_prefix = "", urls = _ARCHIVE_URLS),
        ),
        expect_equal(
            "an archive of other sources is not used",
            flang_rt_sources(_SOURCE, _archive("older")),
            struct(sha256 = "llvm", strip_prefix = "llvm-project", urls = _SOURCE["urls"]),
        ),
        expect_equal("without an archive flang-rt comes from the sources", flang_rt_sources(_SOURCE, None).urls, _SOURCE["urls"]),
        expect_equal("fpm packages link their locked dependencies", build_targets(fpm_build_file(_PACKAGE))["app"].kwargs["deps"], ["//stdlib"]),
        expect_equal(
            "fpm packages link the libraries that have a label",
            build_targets(fpm_build_file(_LINKED, libs = {"blas": Label("//third_party/blas")}))["solver"].kwargs["libs"],
            [str(Label("//third_party/blas"))],
        ),
        expect_equal("fpm packages compile their library source directory", build_targets(fpm_build_file(_PACKAGE))["app"].kwargs["source_dir"], "lib/core"),
        expect_equal("a lock with source directories has no problems", fpm_problems({"packages": [_PACKAGE]}), []),
        expect_equal(
            "a lock from before the source directories names the command that rewrites it",
            fpm_problems({"packages": [{"name": "app"}]}),
            ["package app has no record of its source directory: run `dx generate --apply`"],
        ),
        expect_equal(
            "Flang compiles for the target with the modules of the target",
            target_flags("aarch64-linux-gnu", "out/arm64/mod"),
            ["--target=aarch64-linux-gnu", "-fintrinsic-modules-path", "out/arm64/mod", "-fintrinsic-modules-path", "."],
        ),
        expect_equal("flang-rt comes from the release of the Flang compiler", FLANG_RT["version"], FLANG_VERSION),
    ]

fortran_metadata_tests = load_tests(_checks)
