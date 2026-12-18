"""Analysis tests for the CRT that raw rules_rust linking rules pick on MSVC."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_shared_library", "rust_test")
load("//core:platform_analysistest.bzl", "platform_actions_test")

_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))
_STATIC_CRT = ["libcmt.lib", "libcmtd.lib"]
_DYNAMIC_CRT = ["msvcrt.lib", "msvcrtd.lib"]

def _crt_check(static):
    def check(env, actions):
        links = [action.argv for action in actions if action.mnemonic == "Rustc"]
        asserts.equals(env, 1, len(links), "Rustc actions")
        argv = links[0] if links else []
        crts = [arg.rpartition("DEFAULTLIB:")[2].lower() for arg in argv if "DEFAULTLIB:" in arg.upper()]
        want, other = (_STATIC_CRT, _DYNAMIC_CRT) if static else (_DYNAMIC_CRT, _STATIC_CRT)
        asserts.true(env, [crt for crt in crts if crt in want], "no %s default lib in %s" % (want, crts))
        asserts.equals(env, [], [crt for crt in crts if crt in other], "default libs of the other CRT")
        stray = "/dynamic" if static else "/static"
        paths = [arg.rpartition("LIBPATH:")[2] for arg in argv if "LIBPATH:" in arg.upper()]
        asserts.equals(env, [], [path for path in paths if path.endswith(stray)], "CRT search paths ending in " + stray)

    return check

def _make(flags, static):
    return platform_actions_test(_crt_check(static), config_settings = {
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
        _EXTRA_RUSTC_FLAG: flags,
    })

_static_test = _make(["-Ctarget-feature=+crt-static"], True)
_dynamic_test = _make([], False)
_disabled_test = _make(["-Ctarget-feature=-crt-static"], False)

# rustc links the static CRT when `+crt-static` appears anywhere in the target
# features, even before a `-crt-static` (`Session::crt_static`).
_both_test = _make(["-Ctarget-feature=+crt-static", "-Ctarget-feature=-crt-static"], True)
_rustc_flags_static_test = _make([], True)

def raw_crt_link_tests(name, bin_src, lib_src, size = "small"):
    """Checks that raw rules_rust binaries, tests and shared libraries link the MSVC CRT that +crt-static picks."""
    rust_binary(name = name + "_bin", srcs = [bin_src], edition = "2024", tags = ["manual"])
    rust_test(name = name + "_test", srcs = [bin_src], edition = "2024", size = size, tags = ["manual"])
    rust_shared_library(name = name + "_shared", srcs = [lib_src], edition = "2024", tags = ["manual"])
    rust_binary(
        name = name + "_bin_rustc_flags",
        srcs = [bin_src],
        edition = "2024",
        rustc_flags = ["-Ctarget-feature=+crt-static"],
        tags = ["manual"],
    )
    tests = []
    for kind in ["bin", "test", "shared"]:
        for suffix, test in [("static", _static_test), ("dynamic", _dynamic_test), ("disabled", _disabled_test), ("both", _both_test)]:
            test_name = "%s_%s_%s" % (name, kind, suffix)
            test(name = test_name, target_under_test = ":%s_%s" % (name, kind), size = size)
            tests.append(":" + test_name)
    _rustc_flags_static_test(name = name + "_bin_rustc_flags_static", target_under_test = ":%s_bin_rustc_flags" % name, size = size)
    tests.append(":%s_bin_rustc_flags_static" % name)
    native.test_suite(name = name, tests = tests)
