"""Macro for tests that run fuzz targets through the dx fuzz runner."""

load("//rust:defs.bzl", "rust_test")

visibility(["//..."])

_RUNTIME = Label("//cli/runtime:dx_runtime")

def dx_fuzz_run_test(name, commands, data = [], seed = None, options = ["--runs", "100000", "--seed", "1"], reproducible = False, **kwargs):
    """Runs each engine command through fuzz_run, expecting the planted crash to be found and reproduced.

    The default options bound each run by a fixed count from a fixed seed, not by wall time. reproducible also runs each command again, expecting the same crashing input.
    """
    rootpaths = lambda label: "$(rootpath %s)" % label
    env = {
        "DX_RUNTIME_TOOL": "fuzz_run",
        "FUZZ_COMMANDS": ";".join([" ".join(words) for words in commands]),
        "FUZZ_OPTIONS": " ".join(options),
        "FUZZ_RUN": rootpaths(_RUNTIME),
    }
    if seed:
        env["FUZZ_SEED"] = rootpaths(seed)
    if reproducible:
        env["FUZZ_REPRODUCIBLE"] = "1"
    rust_test(
        name = name,
        crate = Label("//core/tests/fixtures/fuzz:run_test_crate"),
        data = data + [_RUNTIME] + ([seed] if seed else []),
        env = env,
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
        ],
        **kwargs,
    )
