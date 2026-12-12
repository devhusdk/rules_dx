"""Shared bench-output assertion over rust_test."""

load("//rust:defs.bzl", "rust_test")

def dx_bench_output_test(name, command, names, data, native = False, env = {}, size = "small", timeout = "short", **kwargs):
    """Runs a bench command and checks the dx-bench.json it writes holds the named results."""
    bench_env = {
        "BENCH_CHECK": "$(rootpath %s)" % Label("//tools/testing:bench_json_check"),
        "BENCH_COMMAND": "\n".join(command),
        "BENCH_NAMES": "\n".join(names),
    }
    bench_env.update(env)
    if native:
        bench_env["BENCH_NATIVE"] = "1"
    rust_test(
        name = name,
        srcs = [Label("//tools/testing:bench_output_test.rs")],
        data = data + [Label("//tools/testing:bench_json_check")],
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
        ],
        env = bench_env,
        size = size,
        timeout = timeout,
        **kwargs
    )
