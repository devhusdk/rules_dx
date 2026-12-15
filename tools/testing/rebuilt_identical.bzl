"""A test that builds a target in two configurations and compares the bytes of the outputs."""

_ACTION_ENV = "//command_line_option:action_env"

_VARIANTS = ("first", "second")

def _split_impl(_settings, _attr):
    return {
        "first": {_ACTION_ENV: ["TZ=UTC"]},
        "second": {_ACTION_ENV: ["TZ=America/New_York"]},
    }

_split = transition(
    implementation = _split_impl,
    inputs = [],
    outputs = [_ACTION_ENV],
)

def _root(ctx, variant):
    """Returns the runfiles directory, below the workspace, that holds the outputs of variant."""
    return "/".join([part for part in (ctx.label.package, ctx.label.name + "_" + variant) if part])

def _impl(ctx):
    symlinks = {}
    for variant in _VARIANTS:
        root = _root(ctx, variant)
        for f in ctx.split_attr.target[variant][DefaultInfo].files.to_list():
            symlinks[root + "/" + f.short_path.removeprefix("../")] = f
    first, second = [_root(ctx, variant) for variant in _VARIANTS]
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
test -n "$(find -L {first} -type f | head -n 1)"
diff -r {first} {second}
""".format(first = first, second = second), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(symlinks = symlinks))]

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds target twice, each time in its own sandbox and output tree, and fails when the outputs differ.",
    test = True,
    attrs = {"target": attr.label(mandatory = True, cfg = _split, doc = "Target whose outputs must not depend on where or when it is built.")},
)
