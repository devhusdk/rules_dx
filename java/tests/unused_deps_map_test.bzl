"""A test that the JVM dependency map does not depend on the output configuration."""

load("//java/private/quality:jvm_check.bzl", "JvmCheckInfo", "jvm_check_aspect")

_COMPILATION_MODE = "//command_line_option:compilation_mode"

def _split_impl(_settings, _attr):
    return {
        "first": {_COMPILATION_MODE: "fastbuild"},
        "second": {_COMPILATION_MODE: "dbg"},
    }

_split = transition(
    implementation = _split_impl,
    inputs = [],
    outputs = [_COMPILATION_MODE],
)

def _impl(ctx):
    maps = []
    for variant in ("first", "second"):
        copy = ctx.actions.declare_file("%s_%s.jsonl" % (ctx.label.name, variant))
        ctx.actions.symlink(output = copy, target_file = ctx.split_attr.target[variant][JvmCheckInfo].unused_deps[0])
        maps.append(copy)
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
test -s {first}
diff {first} {second}
""".format(first = maps[0].short_path, second = maps[1].short_path), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(files = maps))]

unused_deps_map_test = rule(
    implementation = _impl,
    doc = "Fails when the dependency map of a target differs between two configurations.",
    test = True,
    attrs = {"target": attr.label(mandatory = True, cfg = _split, aspects = [jvm_check_aspect], doc = "Java target whose dependency map is compared.")},
)
