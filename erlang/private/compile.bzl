"""erlc compilation: erlang_bytecode, erlc_opts and the default erlc options."""

load("//core:wrapper.bzl", "dx_append_flags", "dx_prepend_flags")
load(":erl_libs.bzl", "erl_libs_root", "erl_libs_root_path", "erl_libs_roots", "path_join", "relative_to_package")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//elixir/...", "//erlang/..."])

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

_DEBUG_INFO = "+debug_info"

DEFAULT_ERLC_OPTS = [
    "-Werror",
    "+deterministic",
    _DEBUG_INFO,
    "+warn_export_vars",
    "+warn_shadow_vars",
    "+warn_obsolete_guard",
]

DEFAULT_TEST_ERLC_OPTS = [
    "+deterministic",
    _DEBUG_INFO,
    "+warn_export_vars",
    "+warn_shadow_vars",
    "+warn_obsolete_guard",
    "-DTEST=1",
]

def erlc_opts_kwargs(kwargs, defaults):
    """Returns kwargs with defaults around erlc_opts, without the -Werror that follows warnings_as_errors."""

    # Why: the last warning option wins but the first debug_info does, so +debug_info comes after the options of the user.
    before = [opt for opt in defaults if opt not in ["-Werror", _DEBUG_INFO]]
    after = [opt for opt in defaults if opt == _DEBUG_INFO]
    return dx_append_flags(dx_prepend_flags(kwargs, "erlc_opts", before), "erlc_opts", after)

ErlcOptsInfo = provider(
    doc = "A reusable list of erlc options.",
    fields = {"values": "List of string: options passed to erlc in order."},
)

ErlcInputsInfo = provider(
    doc = "What one erlang_bytecode target hands erlc, so a replay can compile the same way.",
    fields = {
        "srcs": "List of File: the sources.",
        "hdrs": "List of File: headers whose directories go on the include path.",
        "beam": "List of File: beams whose directories go on the code path.",
        "staged": "depset of File: the own headers linked for -include_lib and the ERL_LIBS files of every dependency.",
        "erl_libs": "List of struct: the ERL_LIBS roots as erl_libs_root_path takes them, the own headers' root first.",
        "package_dir": "The package directory, first on the include path.",
        "opts": "List of string: the erlc options.",
    },
)

def _erlc_opts_impl(ctx):
    return [ErlcOptsInfo(values = ctx.attr.values)]

erlc_opts = rule(
    implementation = _erlc_opts_impl,
    doc = "Names a list of erlc options for erlang_bytecode.",
    attrs = {"values": attr.string_list(doc = "Options passed to erlc in order.")},
    provides = [ErlcOptsInfo],
)

def dirname(f):
    """Returns the directory of `f`, for Args.map_each."""
    return f.dirname

def _stage(ctx, tree, app_name, hdrs, deps):
    """Links own headers into an ERL_LIBS root of this target and adds the roots every dependency app links once."""
    own = []
    for hdr in hdrs if app_name else []:
        out = ctx.actions.declare_file(path_join(tree, app_name, relative_to_package(ctx.label, hdr)))
        ctx.actions.symlink(output = out, target_file = hdr)
        own.append(out)
    libs = erl_libs_roots(flat_deps(deps))
    roots = [erl_libs_root(ctx, own, tree)] if own else []
    return struct(files = depset(own, transitive = [libs.files]), roots = roots + libs.roots)

def erlc_arguments(args, info, opts):
    """Adds the erlc driver flags for the compile `info` describes, with `opts`, followed by its sources."""
    args.add("--arg=-v")
    if info.package_dir:
        args.add_all(["--arg=-I", "--arg=" + info.package_dir])
    args.add_all(info.erl_libs, map_each = erl_libs_root_path, format_each = "--arg=%s", before_each = "--arg=-I")
    args.add_all(info.erl_libs, map_each = erl_libs_root_path, format_each = "--erl-libs=%s")
    args.add_all(info.hdrs, map_each = dirname, uniquify = True, format_each = "--arg=%s", before_each = "--arg=-I")
    args.add_all(info.beam, map_each = dirname, uniquify = True, format_each = "--arg=%s", before_each = "--arg=-pa")
    args.add_all(opts, format_each = "--opt=%s")
    args.add("--")
    args.add_all(info.srcs)

def erlc_action(ctx, mnemonic, args, inputs, outputs):
    """Runs the erlc driver under the exec OTP with `args`."""
    escript = ctx.attr._escript[DefaultInfo].files_to_run
    ctx.actions.run(
        mnemonic = mnemonic,
        progress_message = "Compiling Erlang %{label}",
        executable = escript,
        arguments = [args],
        inputs = depset([ctx.file._driver], transitive = [inputs]),
        outputs = outputs,
        tools = [escript],
        execution_requirements = {"supports-path-mapping": ""},
        toolchain = _EXEC_TOOLCHAIN_TYPE,
    )

def out_dir(ctx, outs):
    """Fails unless every file of `outs` is in one directory."""
    dirs = {f.dirname: True for f in outs}
    if len(dirs) != 1:
        fail(str(ctx.label) + ": outs must share one directory, got " + ", ".join(sorted(dirs.keys())))

def _erlang_bytecode_impl(ctx):
    outs = ctx.outputs.outs
    out_dir(ctx, outs)
    tree = ctx.label.name + "_deps"
    staged = _stage(ctx, tree, ctx.attr.app_name, ctx.files.hdrs, ctx.attr.deps)
    info = ErlcInputsInfo(
        srcs = ctx.files.srcs,
        hdrs = ctx.files.hdrs,
        beam = ctx.files.beam,
        staged = staged.files,
        erl_libs = staged.roots,
        package_dir = path_join(ctx.label.workspace_root, ctx.label.package),
        opts = ctx.attr.erlc_opts[ErlcOptsInfo].values if ctx.attr.erlc_opts else [],
    )
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add_all(outs[:1], map_each = dirname, format_each = "--out=%s")
    erlc_arguments(args, info, info.opts)
    erlc_action(ctx, "ERLC", args, depset(info.srcs + info.hdrs + info.beam, transitive = [info.staged]), outs)
    return [DefaultInfo(files = depset(outs)), info]

DRIVER_ATTRS = {
    "_driver": attr.label(default = Label("//erlang/private:erlc.escript"), allow_single_file = True),
    "_escript": attr.label(default = Label("//erlang/private/tools:escript_bin"), cfg = "exec", executable = True),
}

_erlang_bytecode = rule(
    implementation = _erlang_bytecode_impl,
    doc = "Compiles Erlang sources to .beam files with erlc.",
    attrs = dict({
        "app_name": attr.string(doc = "The application the sources belong to; its headers are staged for -include_lib."),
        "srcs": attr.label_list(mandatory = True, allow_files = [".erl"], doc = "The .erl files to compile."),
        "hdrs": attr.label_list(allow_files = True, doc = "Headers whose directories go on the include path."),
        "beam": attr.label_list(allow_files = [".beam"], doc = "Beams whose directories go on the code path."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications whose headers and beams the sources use."),
        "erlc_opts": attr.label(providers = [ErlcOptsInfo], doc = "The erlc_opts target with the options to compile with."),
        "outs": attr.output_list(mandatory = True, doc = "The .beam files, all in one directory."),
    }, **DRIVER_ATTRS),
    provides = [DefaultInfo, ErlcInputsInfo],
    toolchains = [_EXEC_TOOLCHAIN_TYPE],
)

def module_name(src):
    """Returns the module an .erl file or label compiles to."""
    return src.rpartition("/")[2].rpartition(":")[2].removesuffix(".erl")

def erlang_bytecode(name, srcs, outs = None, dest = None, **kwargs):
    """Compiles Erlang sources with erlc into outs, or into one dest/<module>.beam per source."""
    if outs == None:
        outs = [dest + "/" + module_name(src) + ".beam" for src in srcs]
    _erlang_bytecode(name = name, srcs = srcs, outs = outs, **kwargs)
