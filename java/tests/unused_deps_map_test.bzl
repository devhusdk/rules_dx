"""A test that the JVM dependency map does not depend on the output configuration."""

load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("//core/testing:defs.bzl", "starlark_test")
load("//java/private/quality:jvm_check.bzl", "JavacCheckInfo", "jvm_check_aspect")

visibility("private")

_COMPILATION_MODE = "//command_line_option:compilation_mode"

def _mode_impl(_settings, attr):
    return {_COMPILATION_MODE: attr.compilation_mode}

_mode = transition(
    implementation = _mode_impl,
    inputs = [],
    outputs = [_COMPILATION_MODE],
)

def _map_impl(ctx):
    copy = ctx.actions.declare_file(ctx.label.name + ".jsonl")
    ctx.actions.symlink(output = copy, target_file = ctx.attr.target[0][JavacCheckInfo].unused_deps[0])
    return [DefaultInfo(files = depset([copy]))]

_map = rule(
    implementation = _map_impl,
    doc = "The dependency map of a target built in one compilation mode.",
    attrs = {
        "compilation_mode": attr.string(mandatory = True, doc = "Compilation mode the target is built in."),
        "target": attr.label(mandatory = True, cfg = _mode, aspects = [jvm_check_aspect], doc = "Java target whose dependency map is copied."),
    },
)

def unused_deps_map_test(name, target, run_time_target, size = "small"):
    """Declares a test that the dependency map of target is the same in fastbuild and dbg, lists a direct dep and keeps one that is also a runtime dep."""
    for mode in ["fastbuild", "dbg"]:
        _map(name = "%s_%s" % (name, mode), compilation_mode = mode, target = target, testonly = True)
    starlark_test(
        name = name + "_lists_deps",
        file_checks = {":%s_fastbuild" % name: '"jars": ["'},
        mode = "execution",
        size = size,
        testonly = True,
    )
    diff_test(
        name = name + "_same",
        file1 = ":%s_fastbuild" % name,
        file2 = ":%s_dbg" % name,
        size = size,
        testonly = True,
    )
    _map(name = name + "_run_time", compilation_mode = "fastbuild", target = run_time_target, testonly = True)
    starlark_test(
        name = name + "_keeps_runtime_deps",
        file_checks = {":%s_run_time" % name: '{"known":"bazel-out/cfg/bin/java/tests/fixtures/unused_deps_map/libdep_upstream-hjar.jar"}'},
        mode = "execution",
        size = size,
        testonly = True,
    )
    native.test_suite(name = name, tests = [name + "_keeps_runtime_deps", name + "_lists_deps", name + "_same"])
