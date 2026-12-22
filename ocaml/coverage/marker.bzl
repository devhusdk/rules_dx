"""Lets a prebuilt executable serve as the ppx of an OCaml module."""

load("//ocaml/private/rules:providers.bzl", "OCamlExecutableInfo")

visibility("private")

def _marker_impl(ctx):
    exe = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = exe, target_file = ctx.executable.exe, is_executable = True)
    return [
        DefaultInfo(
            executable = exe,
            files = depset([exe]),
            runfiles = ctx.runfiles([exe]).merge(ctx.attr.exe[DefaultInfo].default_runfiles),
        ),
        OCamlExecutableInfo(),
    ]

ocaml_executable_marker = rule(
    implementation = _marker_impl,
    doc = "Re-exports an executable with the OCamlExecutableInfo provider so the OCaml rules accept it as a ppx.",
    attrs = {
        "exe": attr.label(executable = True, cfg = "target", mandatory = True, doc = "The executable to re-export."),
    },
    executable = True,
    provides = [DefaultInfo, OCamlExecutableInfo],
)
