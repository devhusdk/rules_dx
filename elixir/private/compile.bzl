"""Compiles Elixir sources into an Erlang application."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "applet_file_name", "coreutils", "coreutils_copy_tree")
load("//elixir/private/toolchain:elixir.bzl", "elixir_dirs")
load("//erlang/private:app.bzl", "app_file")
load("//erlang/private:erl_libs.bzl", "app_lib", "erl_libs_roots")
load("//erlang/private:providers.bzl", "ErlangAppInfo", "flat_deps")

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

_STDLIB = Label("//elixir/private/tools:elixir_stdlib")

_DRIVER_ATTR = attr.label(
    default = Label("//elixir/private/tools:elixir_driver"),
    executable = True,
    cfg = "exec",
    doc = "Runs the Elixir driver script.",
)

def _elixir_bytecode_impl(ctx):
    out = ctx.actions.declare_directory(ctx.attr.dest)
    erl_libs = erl_libs_roots(flat_deps(ctx.attr.deps))
    args = ctx.actions.args()
    args.add("compile")
    args.add(out.path)
    args.add("true" if "--warnings-as-errors" in ctx.attr.elixirc_opts else "false")
    args.add_all(erl_libs.roots, before_each = "--erl-libs")
    args.add_all(ctx.attr.elixirc_opts)
    args.add("--")
    args.add_all(ctx.files.srcs)
    ctx.actions.run(
        mnemonic = "ELIXIRC",
        progress_message = "Compiling %{label} with elixirc",
        executable = ctx.attr._driver[DefaultInfo].files_to_run,
        arguments = [args],
        inputs = depset(ctx.files.srcs + ctx.files.data, transitive = [erl_libs.files]),
        outputs = [out],
    )
    return [DefaultInfo(files = depset([out]))]

elixir_bytecode = rule(
    implementation = _elixir_bytecode_impl,
    doc = "Compiles Elixir sources into one directory of .beam files.",
    attrs = {
        "data": attr.label_list(allow_files = True, doc = "Files the compiler reads."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications the sources need at compile time."),
        "dest": attr.string(mandatory = True, doc = "The output directory below the package."),
        "elixirc_opts": attr.string_list(doc = "elixirc options."),
        "srcs": attr.label_list(allow_files = [".ex"], doc = "Elixir sources."),
        "_driver": _DRIVER_ATTR,
    },
)

def _elixir_ebin_dir_impl(ctx):
    out = ctx.actions.declare_directory(ctx.attr.dest)
    tools = coreutils(ctx)
    args = ctx.actions.args()
    args.add("-r")
    args.add("-t", out.path)
    args.add(ctx.file.beam_files_dir.path + "/.")
    args.add(ctx.file.app_file)
    ctx.actions.run(
        mnemonic = "DxElixirEbin",
        progress_message = "Assembling %{output}",
        executable = tools.path + "/" + applet_file_name("cp", tools.binary.basename),
        arguments = [args],
        inputs = [ctx.file.beam_files_dir, ctx.file.app_file],
        tools = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        toolchain = COREUTILS_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([out]))]

elixir_ebin_dir = rule(
    implementation = _elixir_ebin_dir_impl,
    doc = "Puts the compiled .beam files and the .app file of one application into one ebin directory.",
    attrs = {
        "app_file": attr.label(allow_single_file = [".app"], mandatory = True, doc = "The .app file."),
        "beam_files_dir": attr.label(allow_single_file = True, mandatory = True, doc = "The elixir_bytecode directory."),
        "dest": attr.string(mandatory = True, doc = "The output directory below the package."),
    },
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)

def _elixir_stdlib_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    home, runfiles = elixir_dirs(ctx)
    ebin = home + "/lib/elixir/ebin"
    coreutils_copy_tree(ctx, ebin, [f for f in runfiles.files.to_list() if f.dirname == ebin], out, "DxElixirStdlib")
    lib = app_lib(ctx, "elixir", [], [out], [])
    return [
        DefaultInfo(files = depset([out]), runfiles = ctx.runfiles([out])),
        ErlangAppInfo(
            app_name = "elixir",
            extra_apps = [],
            include = [],
            beam = [out],
            priv = [],
            license_files = [],
            srcs = [],
            deps = [],
            lib_root = lib.lib_root,
            lib_runfiles_root = lib.lib_runfiles_root,
            lib = lib.lib,
        ),
    ]

elixir_stdlib = rule(
    implementation = _elixir_stdlib_impl,
    doc = "The elixir application of the resolved Elixir, one copy every elixir_app shares.",
    provides = [ErlangAppInfo],
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE, COREUTILS_TOOLCHAIN_TYPE],
)

def _elixir_app_info_impl(ctx):
    runfiles = ctx.runfiles(ctx.files.beam + ctx.files.priv)
    for dep in ctx.attr.deps:
        runfiles = runfiles.merge(dep[DefaultInfo].default_runfiles)
    lib = app_lib(ctx, ctx.attr.app_name, [], ctx.files.beam, ctx.files.priv)
    return [
        ErlangAppInfo(
            app_name = ctx.attr.app_name,
            extra_apps = ctx.attr.extra_apps,
            include = [],
            beam = ctx.files.beam,
            priv = ctx.files.priv,
            license_files = ctx.files.license_files,
            srcs = ctx.files.srcs,
            deps = flat_deps(ctx.attr.deps),
            lib_root = lib.lib_root,
            lib_runfiles_root = lib.lib_runfiles_root,
            lib = lib.lib,
        ),
        DefaultInfo(files = depset(ctx.files.beam), runfiles = runfiles),
    ]

elixir_app_info = rule(
    implementation = _elixir_app_info_impl,
    doc = "One compiled Elixir application as ErlangAppInfo.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "beam": attr.label_list(allow_files = True, doc = "The ebin directory."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications this one needs at run time."),
        "extra_apps": attr.string_list(doc = "OTP application names the .app file lists on top of deps."),
        "license_files": attr.label_list(allow_files = True, doc = "License files."),
        "priv": attr.label_list(allow_files = True, doc = "Files of the priv directory."),
        "srcs": attr.label_list(allow_files = True, doc = "Source files."),
    },
    provides = [ErlangAppInfo],
)

def elixir_app(name, app_name, srcs, extra_apps = [], data = [], elixirc_opts = [], deps = [], priv = [], target_compatible_with = None, testonly = False, tags = None, **kwargs):
    """Compiles `srcs` into the application `app_name`; kwargs go to its .app file."""
    common = dict(target_compatible_with = target_compatible_with, testonly = testonly, tags = tags)
    elixir_bytecode(
        name = name + "_beam_files",
        srcs = srcs,
        data = data,
        dest = name + "/beam_files",
        elixirc_opts = elixirc_opts,
        deps = deps,
        **common
    )
    app_file(
        name = name + "_app_file",
        out = app_name + ".app",
        app_name = app_name,
        extra_apps = ["elixir"] + extra_apps,
        modules = [":" + name + "_beam_files"],
        deps = deps,
        **(common | kwargs)
    )
    elixir_ebin_dir(
        name = name + "_ebin",
        beam_files_dir = ":" + name + "_beam_files",
        app_file = ":" + name + "_app_file",
        dest = name + "/ebin",
        **common
    )
    elixir_app_info(
        name = name,
        srcs = srcs,
        app_name = app_name,
        beam = [":" + name + "_ebin"],
        extra_apps = extra_apps,
        license_files = native.glob(["LICENSE*"], allow_empty = True),
        priv = priv,
        deps = [_STDLIB] + deps,
        **common
    )
