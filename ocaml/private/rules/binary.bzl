"""The ocaml_binary rule: links one OCaml executable."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load(":cc.bzl", "add_c_libraries")
load(":compile.bzl", "PATH_MAPPED", "TOOLCHAIN_TYPE", "compile_options")
load(":deps.bzl", "LINKED_PROVIDERS", "deps_depset", "merge_deps")
load(":providers.bzl", "OCamlDepsInfo", "OCamlExecutableInfo")

visibility(["//ocaml/private", "//ocaml/tests/fixtures/negative"])

def _native_link(ctx, args, merged):
    args.add_all(ctx.toolchains[TOOLCHAIN_TYPE].cc_link_opts, before_each = "-ccopt")
    libraries = add_c_libraries(args, cc_common.merge_cc_infos(cc_infos = merged.ccinfos), merged.deps.cc_dsos)
    args.add_all(ctx.attr.cc_linkopts, before_each = "-cclib")
    return struct(
        inputs = depset(libraries.static + libraries.shared, transitive = merged.deps.ofiles + merged.deps.afiles),
        runfiles = libraries.shared,
    )

def _bytecode_link(ctx, args):
    stublibs = ctx.toolchains[TOOLCHAIN_TYPE].dllibs
    args.add("-without-runtime")
    args.add("-I", stublibs[0].dirname)
    args.add("-dllpath", stublibs[0].short_path.rpartition("/")[0])
    args.add("-dllpath", stublibs[0].dirname)
    return struct(inputs = depset(stublibs), runfiles = [])

def _ocaml_binary_impl(ctx):
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"
    merged = merge_deps(ctx.attr.prologue + ctx.attr.deps + [ctx.attr.main] + ctx.attr.epilogue + ctx.attr.cc_deps)
    modules = deps_depset(transitive = merged.deps.cli_link_deps)
    executable = ctx.actions.declare_file(ctx.attr.exe_name or ctx.label.name + (".exe" if native else ".bc"))
    args = ctx.actions.args()
    link = _native_link(ctx, args, merged) if native else _bytecode_link(ctx, args)
    args.add_all(compile_options([opt for opt in toolchain.compile_opts if opt == "-g"], ctx.attr.opts))
    args.add_all(modules)
    args.add("-o", executable)
    ctx.actions.run(
        executable = toolchain.compiler,
        arguments = [args],
        inputs = depset(transitive = [modules, link.inputs, toolchain.link_stdlib]),
        outputs = [executable],
        tools = depset(transitive = [toolchain.compiler_files, toolchain.native_files]),
        env = toolchain.cc_link_env_vars,
        mnemonic = "LinkOCamlExecutable",
        progress_message = "Linking OCaml %{output}",
        execution_requirements = {} if native else PATH_MAPPED,
        toolchain = TOOLCHAIN_TYPE,
    )
    return [
        DefaultInfo(
            executable = executable,
            files = depset([executable]),
            runfiles = ctx.runfiles(link.runfiles + ctx.files.data).merge_all(merged.runfiles + [dep[DefaultInfo].default_runfiles for dep in ctx.attr.data]),
        ),
        OCamlExecutableInfo(),
    ]

ocaml_binary = rule(
    implementation = _ocaml_binary_impl,
    doc = "Links one OCaml executable: machine code, or bytecode that ocamlrun runs.",
    attrs = {
        "main": attr.label(mandatory = True, providers = [OCamlDepsInfo], doc = "The module that holds the entry point."),
        "deps": attr.label_list(providers = LINKED_PROVIDERS, doc = "OCaml targets linked before main, and C libraries a native executable links."),
        "prologue": attr.label_list(providers = LINKED_PROVIDERS, doc = "Targets linked before deps."),
        "epilogue": attr.label_list(providers = LINKED_PROVIDERS, doc = "Targets linked after main."),
        "opts": attr.string_list(doc = "Options of the link."),
        "cc_deps": attr.label_list(providers = [CcInfo], doc = "C libraries a native executable links."),
        "cc_linkopts": attr.string_list(doc = "Options for the C linker of a native executable."),
        "data": attr.label_list(allow_files = True, doc = "Files the executable reads at run time."),
        "exe_name": attr.string(doc = "The executable's file name; defaults to the target name and .bc or .exe."),
    },
    executable = True,
    provides = [OCamlExecutableInfo],
    toolchains = [TOOLCHAIN_TYPE],
)
