"""The ocaml_binary rule: compiles one .ml file and links it into an executable."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:platform_key.bzl", "macos_os_attr", "windows_os_attr")
load(":cc.bzl", "add_c_libraries", "bytecode_c_libraries")
load(":compile.bzl", "PATH_MAPPED", "TOOLCHAIN_TYPE", "capitalized", "compile_options")
load(":deps.bzl", "LINKED_PROVIDERS", "deps_depset", "merge_deps")
load(":module.bzl", "MODULE_ATTRS", "compile_module")
load(":providers.bzl", "OCamlExecutableInfo", "OCamlMemberInfo", "OCamlSignatureInfo")

visibility(["//ocaml/private"])

_PROGRAM = "Dune__exe"

def _dirname(file):
    return file.dirname

def _dllib_name(file):
    return file.basename.removesuffix(".dylib") + ".so" if file.extension == "dylib" else file.basename

def _native_link(ctx, args, merged):
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    args.add_all(toolchain.cc_link_opts, before_each = "-ccopt")
    libraries = add_c_libraries(args, cc_common.merge_cc_infos(cc_infos = merged.ccinfos), merged.deps.cc_dsos, toolchain.windows)
    args.add_all(ctx.attr.cc_linkopts, before_each = "-cclib")
    return struct(
        inputs = depset(libraries.static + libraries.shared, transitive = merged.deps.ofiles + merged.deps.afiles),
        runfiles = libraries.shared,
        dllibs = [],
    )

def _bytecode_link(ctx, args, merged):
    c_libraries = bytecode_c_libraries(ctx, ctx.label.name + "_cc_deps", cc_common.merge_cc_infos(cc_infos = merged.ccinfos), merged.deps.cc_dsos)
    dllibs = {}
    for file in depset(transitive = merged.deps.dllibs).to_list() + c_libraries:
        name = _dllib_name(file)
        if name in dllibs:
            fail("{}: two packages have C stubs in a file named {}".format(ctx.label, name))
        dllibs[name] = ctx.actions.declare_file("{}.dllibs/{}".format(ctx.label.name, name))
        ctx.actions.symlink(output = dllibs[name], target_file = file)
    args.add_all([_dllib_name(file) for file in c_libraries], before_each = "-dllib")
    stublibs = ctx.toolchains[TOOLCHAIN_TYPE].dllibs
    args.add("-without-runtime")
    args.add("-I", stublibs[0].dirname)
    args.add("-dllpath", stublibs[0].short_path.rpartition("/")[0])
    args.add("-dllpath", stublibs[0].dirname)
    args.add_all(dllibs.values(), before_each = "-I", map_each = _dirname, uniquify = True)
    return struct(
        inputs = depset(stublibs + dllibs.values() + c_libraries),
        runfiles = dllibs.values() + c_libraries,
        dllibs = dllibs.values(),
    )

def _link_deps(ctx, main):
    prologue = merge_deps(ctx.attr.prologue)
    epilogue = merge_deps(ctx.attr.epilogue)
    return struct(
        deps = struct(**{
            field: getattr(prologue.deps, field) + [getattr(main.deps, field)] + getattr(epilogue.deps, field)
            for field in ["afiles", "cc_dsos", "cli_link_deps", "dllibs", "ofiles"]
        }),
        runfiles = prologue.runfiles + [main.runfiles] + epilogue.runfiles,
        ccinfos = prologue.ccinfos + [main.cc] + epilogue.ccinfos,
    )

def _main_member(ctx):
    """Returns the OCamlMemberInfo that keeps the name of main free for a library module; None when the target names the module itself."""
    if ctx.attr.module_name or (ctx.attr.sig and OCamlSignatureInfo in ctx.attr.sig):
        return None
    name = capitalized(ctx.file.main.basename.removesuffix(".ml"))
    return OCamlMemberInfo(library = _PROGRAM, name = name, modname = _PROGRAM + "__" + name)

def _ocaml_binary_impl(ctx):
    toolchain = ctx.toolchains[TOOLCHAIN_TYPE]
    native = toolchain.target == "sys"

    # Why: two executables of one package may compile the same file, so each has its own directory.
    main = compile_module(ctx, ctx.file.main, ctx.file.main.basename.removesuffix(".ml"), ctx.label.name + "/", member = _main_member(ctx))
    merged = _link_deps(ctx, main)
    modules = deps_depset(transitive = merged.deps.cli_link_deps)
    executable = ctx.actions.declare_file(ctx.attr.exe_name or ctx.label.name + (".exe" if native else ".bc"))
    args = ctx.actions.args()
    link = _native_link(ctx, args, merged) if native else _bytecode_link(ctx, args, merged)
    args.add_all(compile_options([opt for opt in toolchain.compile_opts if opt == "-g"], ctx.attr.linkopts))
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
            runfiles = ctx.runfiles(link.runfiles).merge_all(merged.runfiles),
        ),
        OCamlExecutableInfo(dllibs = link.dllibs),
        main.groups,
    ]

ocaml_binary = rule(
    implementation = _ocaml_binary_impl,
    doc = "Compiles main and links it into an OCaml executable: machine code, or bytecode that ocamlrun runs.",
    attrs = MODULE_ATTRS | {
        "main": attr.label(allow_single_file = [".ml"], mandatory = True, doc = "The .ml file that holds the entry point."),
        "prologue": attr.label_list(providers = LINKED_PROVIDERS, doc = "Targets linked before deps."),
        "epilogue": attr.label_list(providers = LINKED_PROVIDERS, doc = "Targets linked after main."),
        "linkopts": attr.string_list(doc = "Options of the link."),
        "cc_linkopts": attr.string_list(doc = "Options for the C linker of a native executable."),
        "exe_name": attr.string(doc = "The executable's file name; defaults to the target name and .bc or .exe."),
        "_macos": macos_os_attr(),
        "_windows_os": windows_os_attr(),
    },
    executable = True,
    provides = [OCamlExecutableInfo],
    fragments = ["apple", "cpp"],
    toolchains = [TOOLCHAIN_TYPE] + use_cc_toolchain(),
)
