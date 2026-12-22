"""Runs a rust_fuzz_test on Windows with each MSVC CRT, whichever one .bazelrc picks."""

load("//core:platform_key.bzl", "platform_constraints")
load("//core/testing:configured_srcs.bzl", "configured_srcs_rule")
load("//core/tests/fixtures/fuzz:run_test.bzl", "dx_fuzz_run_test")

visibility(["//rust/tests/fixtures/fuzz"])

_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))

_dynamic_crt = configured_srcs_rule({_EXTRA_RUSTC_FLAG: []})
_static_crt = configured_srcs_rule({_EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"]})

def fuzz_crt_tests(name, fuzz_target, seed):
    """Checks that fuzz_target finds its planted crash with the dynamic and the static CRT, which link different AddressSanitizer thunks."""
    tests = []
    for crt, built_with in [("dynamic", _dynamic_crt), ("static", _static_crt)]:
        binary = "{}_{}".format(name, crt)
        built_with(name = binary, testonly = True, srcs = [fuzz_target], target_compatible_with = platform_constraints("windows_x86_64"))
        dx_fuzz_run_test(
            name = binary + "_run_test",
            timeout = "short",
            commands = [["libfuzzer", "$(rootpath :{})".format(binary)]],
            data = [":" + binary],
            seed = seed,
        )
        tests.append(":" + binary + "_run_test")
    native.test_suite(name = name, tests = tests)
