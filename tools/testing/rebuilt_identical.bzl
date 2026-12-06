"""A test that builds a target in two configurations and compares the bytes of the outputs."""

def _split_impl(_settings, _attr):
    return {
        "first": {str(Label("//tools/testing:rebuild_salt")): "first"},
        "second": {str(Label("//tools/testing:rebuild_salt")): "second"},
    }

_split = transition(
    implementation = _split_impl,
    inputs = [],
    outputs = [str(Label("//tools/testing:rebuild_salt"))],
)

def _collect(ctx, variant, files):
    out = ctx.actions.declare_directory(ctx.label.name + "_" + variant)
    ctx.actions.run_shell(
        inputs = files,
        outputs = [out],
        command = 'out="$1"; shift; for f in "$@"; do if [ -d "$f" ]; then cp -R "$f"/. "$out"; else cp "$f" "$out"; fi; done',
        arguments = [out.path] + [f.path for f in files],
        mnemonic = "RebuiltCollect",
    )
    return out

def _impl(ctx):
    first, second = [_collect(ctx, v, ctx.split_attr.target[v][DefaultInfo].files.to_list()) for v in ("first", "second")]
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
diff -r {first} {second}
""".format(first = first.short_path, second = second.short_path), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(files = [first, second]))]

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds target twice, each time in its own sandbox and output tree, and fails when the outputs differ.",
    test = True,
    attrs = {"target": attr.label(mandatory = True, cfg = _split, doc = "Target whose outputs must not depend on where or when it is built.")},
)
