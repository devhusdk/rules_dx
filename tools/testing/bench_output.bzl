"""Shared bench-output assertion over rust_test."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//rust:defs.bzl", "rust_test")

visibility(["//cc/tests/fixtures/bench", "//d/tests/fixtures/bench", "//go/tests/fixtures/bench", "//haskell/tests/fixtures/bench", "//ocaml/tests/fixtures/bench", "//rust/tests/fixtures/bench", "//swift/tests/fixtures/bench", "//zig/tests/fixtures/bench"])

def _command_impl(ctx):
    command = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(command, "".join([ctx.expand_location(word, ctx.attr.data) + "\n" for word in ctx.attr.command]))
    runfiles = ctx.runfiles([command], transitive_files = depset(transitive = [target[DefaultInfo].files for target in ctx.attr.data]))
    return [DefaultInfo(
        files = depset([command]),
        runfiles = runfiles.merge_all([target[DefaultInfo].default_runfiles for target in ctx.attr.data]),
    )]

_bench_command = rule(
    implementation = _command_impl,
    doc = "Writes a bench command line, one word per line, and carries its data built without coverage: a covered bench test only runs in the environment its own test action sets.",
    attrs = {
        "command": attr.string_list(doc = "The words of the command; $(rootpath) expands over data.", mandatory = True),
        "data": attr.label_list(doc = "The bench and the files it needs.", allow_files = True, cfg = no_coverage_transition),
    },
)

def dx_bench_output_test(name, command, names, data, native = False, env = {}, size = "small", timeout = "short", **kwargs):
    """Runs a bench command and checks the dx-bench.json it writes holds the named results."""
    command_name = name + "_command"
    _bench_command(
        name = command_name,
        testonly = True,
        command = command,
        data = data,
        tags = ["manual"],
        target_compatible_with = kwargs.get("target_compatible_with"),
        visibility = ["//visibility:private"],
    )
    bench_env = {
        "BENCH_CHECK": "$(rootpath %s)" % Label("//tools/testing:bench_json_check"),
        "BENCH_COMMAND": "$(rootpath :%s)" % command_name,
        "BENCH_NAMES": "\n".join(names),
    }
    bench_env.update(env)
    if native:
        bench_env["BENCH_NATIVE"] = "1"
    rust_test(
        name = name,
        crate = Label("//tools/testing:bench_output_test_crate"),
        data = [":" + command_name, Label("//tools/testing:bench_json_check")],
        deps = [
            Label("//cli/test_scratch:dx_test_scratch"),
            Label("//tools/testing:dx_testing"),
        ],
        env = bench_env,
        size = size,
        timeout = timeout,
        **kwargs,
    )
