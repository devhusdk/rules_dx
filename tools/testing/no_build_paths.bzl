"""A test that fails when the outputs of a target name the directory they were built in."""

visibility(["//d/tests", "//ocaml/tests/fixtures/runtime", "//ruby/tests", "//tools/docs/dotnet/fixture/csharp", "//tools/docs/elixir/fixture", "//tools/docs/python/fixture", "//tools/docs/typescript/fixture"])

def _files(target, groups):
    if not groups:
        return target[DefaultInfo].files.to_list()
    return [f for group in groups for f in getattr(target[OutputGroupInfo], group).to_list()]

def _impl(ctx):
    files = [f for target in ctx.attr.targets for f in _files(target, ctx.attr.output_groups)]
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
test -n "$(find -L {paths} -type f | head -n 1)" || {{ echo "no output files to scan" >&2; exit 1; }}
base=$(readlink -f "{first}")
base=${{base%%/execroot/*}}
bad=$({{
  grep -RaF -l -e /execroot/ -e /sandbox/linux-sandbox/ -e "$base/" {paths} || true
  grep -RaE -l '/[0-9a-f]{{64}}/[0-9a-f]{{8}}(-[0-9a-f]{{4}}){{3}}-[0-9a-f]{{12}}/' {paths} || true
}} | sort -u)
if [ -n "$bad" ]; then
  echo "outputs name the build directory or a repository cache entry:" >&2
  echo "$bad" >&2
  exit 1
fi
""".format(paths = " ".join([f.short_path for f in files]), first = files[0].short_path), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(files = files))]

no_build_paths_test = rule(
    implementation = _impl,
    doc = "Fails when an output file of the targets contains an execroot, sandbox, output base or repository cache entry path.",
    test = True,
    attrs = {
        "output_groups": attr.string_list(doc = "Output groups to scan instead of the default files."),
        "targets": attr.label_list(mandatory = True, doc = "Targets whose outputs must not name the build directory."),
    },
)
