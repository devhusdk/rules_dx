"""Compiles Elixir sources into an Erlang application."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy_tree")
load("//elixir/private/toolchain:elixir.bzl", "elixir_dirs")
load("//erlang/private:app.bzl", "app_file")
load("//erlang/private:compile.bzl", "ErlcInputsInfo", "erlang_bytecode", _erlc_opts = "erlc_opts")
load("//erlang/private:erl_libs.bzl", "app_providers", "compile_erl_libs", "erl_libs_root_path")
load("//erlang/private:providers.bzl", "ErlangAppInfo")

visibility(["//elixir/private/tools", "//erlang/private/quality"])

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

_STDLIB = Label("//elixir/private/tools:elixir_stdlib")

_DRIVER_ATTR = attr.label(
    default = Label("//elixir/private/tools:elixir_driver"),
    executable = True,
    cfg = "exec",
    doc = "Runs the Elixir driver script.",
)

ElixirCompileInfo = provider(
    doc = "What the compile of one elixir_bytecode target reads next to its sources.",
    fields = {"erl_libs": "The ERL_LIBS roots of the app itself and its deps, as compile_erl_libs returns them."},
)

def elixirc_arguments(args, label, erl_libs, erlang, opts, srcs):
    """Adds the arguments both commands of the Elixir driver that run elixirc end with; the compiler runs in the package of label."""
    args.add("/".join([part for part in [label.workspace_root, label.package] if part]) or ".")
    args.add_all(erl_libs.roots, map_each = erl_libs_root_path, before_each = "--erl-libs")
    args.add_all(erlang, before_each = "--erlang")
    args.add_all(opts)
    args.add("--")
    args.add_all(srcs)

def _elixir_bytecode_impl(ctx):
    out = ctx.actions.declare_directory(ctx.attr.dest)
    erl_libs = compile_erl_libs(ctx, ctx.file.app_file, ctx.files.priv, ctx.attr.deps)
    args = ctx.actions.args()
    args.add("compile")
    args.add_all([out], expand_directories = False)
    args.add(erl_libs.app_file)
    args.add("true" if "--warnings-as-errors" in ctx.attr.elixirc_opts else "false")
    elixirc_arguments(args, ctx.label, erl_libs, ctx.files.erlang, ctx.attr.elixirc_opts, ctx.files.srcs)
    ctx.actions.run(
        mnemonic = "ELIXIRC",
        progress_message = "Compiling %{label} with elixirc",
        executable = ctx.attr._driver[DefaultInfo].files_to_run,
        arguments = [args],
        inputs = depset(ctx.files.srcs + ctx.files.erlang + ctx.files.data, transitive = [erl_libs.files]),
        outputs = [out],
        execution_requirements = {"supports-path-mapping": ""},
    )
    return [DefaultInfo(files = depset([out])), ElixirCompileInfo(erl_libs = erl_libs)]

elixir_bytecode = rule(
    implementation = _elixir_bytecode_impl,
    doc = "Compiles Elixir sources into one ebin directory: the .beam files and the .app file listing them.",
    attrs = {
        "app_file": attr.label(allow_single_file = [".app"], mandatory = True, doc = "The .app file with an empty modules key; the action writes it into the directory with the compiled modules."),
        "data": attr.label_list(allow_files = True, doc = "Files the compiler reads."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications the sources need at compile time."),
        "dest": attr.string(mandatory = True, doc = "The output directory below the package."),
        "elixirc_opts": attr.string_list(doc = "elixirc options."),
        "erlang": attr.label_list(allow_files = [".beam"], doc = "The compiled Erlang modules of the same application, which the sources can call at compile time."),
        "priv": attr.label_list(allow_files = True, doc = "Files of the priv directory, which the sources can read at compile time."),
        "srcs": attr.label_list(allow_files = [".ex"], doc = "Elixir sources."),
        "_driver": _DRIVER_ATTR,
    },
)

def _elixir_stdlib_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    home, runfiles = elixir_dirs(ctx)
    ebin = home + "/lib/elixir/ebin"
    coreutils_copy_tree(ctx, ebin, [f for f in runfiles.files.to_list() if f.dirname == ebin], out, "DxElixirStdlib")
    return app_providers(ctx, "elixir", [out])

elixir_stdlib = rule(
    implementation = _elixir_stdlib_impl,
    doc = "The elixir application of the resolved Elixir, one copy every elixir_app shares.",
    provides = [ErlangAppInfo],
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE, COREUTILS_TOOLCHAIN_TYPE],
)

def _elixir_app_info_impl(ctx):
    return app_providers(
        ctx,
        ctx.attr.app_name,
        ctx.files.beam,
        include = ctx.files.hdrs,
        priv = ctx.files.priv,
        extra_apps = ctx.attr.extra_apps,
        license_files = ctx.files.license_files,
        srcs = ctx.files.srcs,
        deps = ctx.attr.deps,
    )

elixir_app_info = rule(
    implementation = _elixir_app_info_impl,
    doc = "One compiled Elixir application as ErlangAppInfo.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "beam": attr.label_list(allow_files = True, doc = "The ebin directory."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications this one needs at run time."),
        "erlang": attr.label_list(providers = [ErlcInputsInfo], doc = "The compile of the Erlang sources, whose modules are already in the ebin directory."),
        "extra_apps": attr.string_list(doc = "OTP application names the .app file lists on top of deps."),
        "hdrs": attr.label_list(allow_files = [".hrl"], doc = "Headers other applications may include."),
        "license_files": attr.label_list(allow_files = True, doc = "License files."),
        "priv": attr.label_list(allow_files = True, doc = "Files of the priv directory."),
        "srcs": attr.label_list(allow_files = True, doc = "Source files."),
    },
    provides = [ErlangAppInfo],
)

def elixir_app(name, app_name, srcs, extra_apps = [], data = [], elixirc_opts = [], erlc_opts = [], deps = [], priv = [], target_compatible_with = None, testonly = False, tags = None, **kwargs):
    """Compiles `srcs` into the application `app_name`; kwargs go to its .app file."""
    common = dict(target_compatible_with = target_compatible_with, testonly = testonly, tags = tags)
    app_file(
        name = name + "_app_file",
        out = app_name + ".app",
        app_name = app_name,
        extra_apps = ["elixir"] + extra_apps,
        modules_from_compile = True,
        deps = deps,
        **(common | kwargs),
    )
    listed = srcs if type(srcs) == "list" else []
    erl = [src for src in listed if src.endswith(".erl")]
    hdrs = [src for src in listed if src.endswith(".hrl")]
    erlang = []
    if erl:
        erlang = [":" + name + "_erlang_beam_files"]
        _erlc_opts(name = name + "_erlc_opts", values = erlc_opts, **common)
        erlang_bytecode(
            name = name + "_erlang_beam_files",
            srcs = erl,
            hdrs = hdrs,
            app_name = app_name,
            dest = name + "/erlang",
            erlc_opts = ":" + name + "_erlc_opts",
            deps = deps,
            **common,
        )
    elixir_bytecode(
        name = name + "_beam_files",
        srcs = [src for src in srcs if src not in erl + hdrs] if erl or hdrs else srcs,
        data = data,
        app_file = ":" + name + "_app_file",
        dest = name + "/ebin",
        elixirc_opts = elixirc_opts,
        erlang = erlang,
        priv = priv,
        deps = deps,
        **common,
    )
    elixir_app_info(
        name = name,
        srcs = srcs,
        app_name = app_name,
        beam = [":" + name + "_beam_files"],
        erlang = erlang,
        extra_apps = extra_apps,
        hdrs = [hdr for hdr in hdrs if hdr.startswith("include/")],
        license_files = native.glob(["LICENSE*"], allow_empty = True),
        priv = priv,
        deps = [_STDLIB] + deps,
        **common,
    )
