"""Builds the bisect_ppx tools as bytecode, for a platform where dune cannot run."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_language_kwargs")
load("//ocaml/private:defs.bzl", "OCAML_COMPATIBLE_WITH", "launcher_descriptor")
load("//ocaml/private/rules:providers.bzl", "OCamlExecutableInfo")

visibility(["//ocaml/coverage", "//ocaml/private/coverage"])

def _bisect_bytecode_tool_impl(ctx):
    runtime = ctx.attr._ocamlrun[DefaultInfo]
    ocamlrun = runtime.files.to_list()[0]
    dist = ocamlrun.path.rpartition("/bin/")[0]
    stublibs = "/lib/ocaml/stublibs"
    bytecode = ctx.actions.declare_file(ctx.label.name + ".bc")
    args = ctx.actions.args()
    args.add_all([ctx.attr.tool, ctx.file._workspace.dirname, dist, bytecode])
    args.add_all([dist + stublibs, ocamlrun.short_path.rpartition("/bin/")[0] + stublibs])
    ctx.actions.run(
        executable = ctx.executable._build,
        arguments = [args],
        inputs = depset(ctx.files._srcs + [ctx.file._workspace], transitive = [ctx.attr._tree[DefaultInfo].files]),
        outputs = [bytecode],
        env = {"OCAMLLIB": dist + "/lib/ocaml"},
        mnemonic = "DxBisectBytecode",
        progress_message = "Building %{label} as bytecode",
    )
    launcher, _, runfiles = write_native_launcher(ctx, launcher_descriptor(rlocation_path(ctx, ocamlrun), rlocation_path(ctx, bytecode)))
    return [
        DefaultInfo(
            executable = launcher,
            files = depset([launcher]),
            runfiles = ctx.runfiles([bytecode, ocamlrun]).merge_all([runfiles, runtime.default_runfiles]),
        ),
        OCamlExecutableInfo(),
    ]

_bisect_bytecode_tool = rule(
    implementation = _bisect_bytecode_tool_impl,
    doc = "Builds one bisect_ppx tool with ocamlc alone and runs it on the pinned ocamlrun.",
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "tool": attr.string(mandatory = True, values = ["driver", "report"], doc = "The ppx driver or the report tool."),
        "_build": attr.label(default = "//ocaml/private/coverage:bisect_bytecode", executable = True, cfg = "exec"),
        "_ocamlrun": attr.label(default = "@dx_ocaml_toolchains//:ocamlrun", allow_files = True),
        "_srcs": attr.label(default = "@dx_ocaml_tools_duniverse//:bisect_srcs"),
        "_tree": attr.label(default = "@dx_ocaml_toolchains//:tree", allow_files = True),
        "_workspace": attr.label(default = "@dx_ocaml_tools_duniverse//:dune-project", allow_single_file = True),
    },
    executable = True,
    provides = [DefaultInfo, OCamlExecutableInfo],
)

def bisect_bytecode_tool(name, **kwargs):
    """Builds one bisect_ppx tool as bytecode; the OCaml platforms are appended to target_compatible_with."""
    _bisect_bytecode_tool(name = name, **dx_language_kwargs(kwargs, OCAML_COMPATIBLE_WITH))
