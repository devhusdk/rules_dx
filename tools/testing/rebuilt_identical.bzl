"""A test that builds a target in two configurations and compares the bytes of the outputs."""

_ACTION_ENV = "//command_line_option:action_env"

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

def _collect(ctx, variant, files):
    out = ctx.actions.declare_directory(ctx.label.name + "_" + variant)
    args = ctx.actions.args()
    args.add(out.path)
    for f in files:
        args.add(f.short_path.removeprefix("../"))
        args.add(f.path)
    ctx.actions.run_shell(
        inputs = files,
        outputs = [out],
        command = 'out="$1"; shift; while [ $# -gt 0 ]; do mkdir -p "$out/$1"; if [ -d "$2" ]; then cp -R "$2"/. "$out/$1"; else rmdir "$out/$1"; mkdir -p "$out/$(dirname "$1")"; cp "$2" "$out/$1"; fi; shift 2; done',
        arguments = [args],
        mnemonic = "RebuiltCollect",
    )
    return out

def _impl(ctx):
    first, second = [_collect(ctx, v, ctx.split_attr.target[v][DefaultInfo].files.to_list()) for v in ("first", "second")]
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
test -n "$(find -L {first} -type f | head -n 1)"
diff -r {first} {second}
""".format(first = first.short_path, second = second.short_path), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(files = [first, second]))]

rebuilt_identical_test = rule(
    implementation = _impl,
    doc = "Builds target twice, each time in its own sandbox and output tree, and fails when the outputs differ.",
    test = True,
    attrs = {"target": attr.label(mandatory = True, cfg = _split, doc = "Target whose outputs must not depend on where or when it is built.")},
)
