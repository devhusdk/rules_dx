"""Compiles Elixir sources into an Erlang application."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy_tree")
load("//elixir/private:providers.bzl", "ElixirRunInfo", "ElixirTestInfo")
load("//elixir/private/toolchain:elixir.bzl", "elixir_dirs")
load("//erlang/private:app.bzl", "app_file")
load("//erlang/private:compile.bzl", "ErlcInputsInfo", "erlang_bytecode", _erlc_opts = "erlc_opts")
load("//erlang/private:erl_libs.bzl", "app_providers", "app_with_deps", "compile_erl_libs", "distinct", "erl_libs_root_path")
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
    fields = {
        "erl_libs": "The ERL_LIBS roots of the app itself and its deps, as compile_erl_libs returns them.",
        "config": "The struct of env and entry File of the Mix configuration this compile loads, or None.",
        "config_files": "The files that configuration reads.",
        "env": "The Mix environment of this compile.",
        "test_beam": "The ebin directory compiled for the test environment, or None when tests use this one.",
    },
)

def test_app(dep):
    """Returns what tests load for one dependency: its test environment compile when it has one."""
    return dep[ElixirTestInfo].app if ElixirTestInfo in dep else dep

def _carried_run_info(deps):
    infos = [dep[ElixirRunInfo] for dep in deps if ElixirRunInfo in dep]
    if not infos:
        return []
    return [ElixirRunInfo(
        configs = distinct([config for info in infos for config in info.configs]),
        env = "",
        files = depset(transitive = [info.files for info in infos]),
    )]

def _carried_test_info(target, deps):
    tested = [dep[ElixirTestInfo] for dep in deps if ElixirTestInfo in dep]
    if not tested:
        return []
    return [ElixirTestInfo(
        app = app_with_deps(target, [test_app(dep) for dep in deps]),
        configs = distinct([config for info in tested for config in info.configs]),
        files = depset(transitive = [info.files for info in tested]),
    )]

def _elixir_carry_aspect_impl(target, ctx):
    if ErlangAppInfo not in target or ElixirRunInfo in target:
        return []
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream:
        return [upstream[info] for info in [ElixirRunInfo, ElixirTestInfo] if info in upstream]
    deps = getattr(ctx.rule.attr, "deps", [])
    return _carried_run_info(deps) + _carried_test_info(target, deps)

elixir_carry_aspect = aspect(
    implementation = _elixir_carry_aspect_impl,
    doc = "Gives an application that is not Elixir the Mix configurations and test compiles of the Elixir applications below it.",
    attr_aspects = ["deps", "upstream"],
)

def add_mix_config(args, config):
    """Adds the argument that makes the Elixir driver load one Mix configuration."""
    args.add_all([config.entry], before_each = "--mix-config", format_each = config.env + ":%s")

def elixirc_arguments(args, label, erl_libs, erlang, opts, srcs, config = None, no_warn_undefined = [], mix_exs = []):
    """Adds the arguments both commands of the Elixir driver that run elixirc end with; the compiler runs in the package of label."""
    args.add_all(mix_exs, before_each = "--mix-exs")
    args.add("/".join([part for part in [label.workspace_root, label.package] if part]) or ".")
    args.add_all(erl_libs.roots, map_each = erl_libs_root_path, before_each = "--erl-libs")
    args.add_all(erlang, before_each = "--erlang")
    if config:
        add_mix_config(args, config)
    args.add_all(no_warn_undefined, before_each = "--no-warn-undefined")
    args.add_all(opts)
    args.add("--")
    args.add_all(srcs)

def _config_entry(label, files):
    entries = [f for f in files if f.basename == "config.exs"]
    if files and len(entries) != 1:
        fail("{}: mix_config needs exactly one config.exs, got {}".format(label, entries))
    return entries[0] if entries else None

def _compile(ctx, dest, deps, config, libs_name):
    out = ctx.actions.declare_directory(dest)
    erl_libs = compile_erl_libs(ctx, ctx.file.app_file, ctx.files.priv, deps, name = libs_name)
    args = ctx.actions.args()
    args.add("compile")
    args.add_all([out], expand_directories = False)
    args.add(erl_libs.app_file)
    args.add("true" if "--warnings-as-errors" in ctx.attr.elixirc_opts else "false")
    elixirc_arguments(args, ctx.label, erl_libs, ctx.files.erlang, ctx.attr.elixirc_opts, ctx.files.srcs, config, ctx.attr.no_warn_undefined, ctx.files.mix_exs)
    ctx.actions.run(
        mnemonic = "ELIXIRC",
        progress_message = "Compiling %{label} with elixirc" + (" for " + config.env if config else ""),
        executable = ctx.attr._driver[DefaultInfo].files_to_run,
        arguments = [args],
        inputs = depset(ctx.files.srcs + ctx.files.erlang + ctx.files.data + ctx.files.mix_config + ctx.files.mix_exs, transitive = [erl_libs.files]),
        outputs = [out],
        execution_requirements = {"supports-path-mapping": ""},
    )
    return out, erl_libs

def _elixir_bytecode_impl(ctx):
    entry = _config_entry(ctx.label, ctx.files.mix_config)
    env = ctx.attr.mix_env or ("prod" if ctx.var["COMPILATION_MODE"] == "opt" else "dev")
    config = struct(env = env, entry = entry) if entry else None
    out, erl_libs = _compile(ctx, ctx.attr.dest, ctx.attr.deps, config, ctx.label.name)
    test_beam = None
    if not ctx.attr.mix_env and (entry or [dep for dep in ctx.attr.deps if ElixirTestInfo in dep]):
        test_beam, _ = _compile(
            ctx,
            ctx.attr.dest + "_test_env",
            [test_app(dep) for dep in ctx.attr.deps],
            struct(env = "test", entry = entry) if entry else None,
            ctx.label.name + "_test_env",
        )
    return [
        DefaultInfo(files = depset([out])),
        ElixirCompileInfo(erl_libs = erl_libs, config = config, config_files = ctx.files.mix_config, env = env, test_beam = test_beam),
    ]

elixir_bytecode = rule(
    implementation = _elixir_bytecode_impl,
    doc = "Compiles Elixir sources into one ebin directory: the .beam files and the .app file listing them.",
    attrs = {
        "app_file": attr.label(allow_single_file = [".app"], mandatory = True, doc = "The .app file with an empty modules key; the action writes it into the directory with the compiled modules."),
        "data": attr.label_list(allow_files = True, doc = "Files the compiler reads."),
        "deps": attr.label_list(providers = [ErlangAppInfo], aspects = [elixir_carry_aspect], doc = "Applications the sources need at compile time."),
        "dest": attr.string(mandatory = True, doc = "The output directory below the package."),
        "elixirc_opts": attr.string_list(doc = "elixirc options."),
        "erlang": attr.label_list(allow_files = [".beam"], doc = "The compiled Erlang modules of the same application, which the sources can call at compile time."),
        "mix_config": attr.label_list(allow_files = [".exs"], doc = "config.exs and the files it imports, loaded before the compile."),
        "mix_exs": attr.label(allow_single_file = [".exs"], doc = "The mix.exs whose application/0 entries the .app file takes, and whose project the sources can read at compile time."),
        "mix_env": attr.string(values = ["", "dev", "prod", "test"], doc = "The Mix environment of builds and tests; empty is prod under -c opt, dev otherwise, and test for tests."),
        "no_warn_undefined": attr.string_list(doc = "Modules and functions, written as in Elixir, whose absence is no warning."),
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

def _app_info(ctx, beam, deps, name = None):
    return app_providers(
        ctx,
        ctx.attr.app_name,
        beam,
        include = ctx.files.hdrs,
        priv = ctx.files.priv,
        extra_apps = ctx.attr.extra_apps,
        license_files = ctx.files.license_files,
        srcs = ctx.files.srcs,
        deps = deps,
        name = name,
        priv_targets = ctx.attr.priv,
    )

def _test_info(ctx, compiled):
    tested = [dep[ElixirTestInfo] for dep in ctx.attr.deps if ElixirTestInfo in dep]
    if not compiled.config and not tested:
        return []
    erlang_app, default = _app_info(
        ctx,
        [compiled.test_beam] if compiled.test_beam else ctx.files.beam,
        [test_app(dep) for dep in ctx.attr.deps],
        name = ctx.label.name + "_test_env",
    )
    own = []
    if compiled.config:
        own = [struct(env = "test" if compiled.test_beam else compiled.config.env, entry = compiled.config.entry)]
    return [ElixirTestInfo(
        app = {ErlangAppInfo: erlang_app, DefaultInfo: default},
        configs = distinct([config for info in tested for config in info.configs] + own),
        files = depset(compiled.config_files, transitive = [info.files for info in tested]),
    )]

def _run_info(ctx, compiled):
    deps = [dep[ElixirRunInfo] for dep in ctx.attr.deps if ElixirRunInfo in dep]
    return ElixirRunInfo(
        configs = distinct([config for info in deps for config in info.configs] + ([compiled.config] if compiled.config else [])),
        env = compiled.env,
        files = depset(compiled.config_files, transitive = [info.files for info in deps]),
    )

def _elixir_app_info_impl(ctx):
    compiled = ctx.attr.beam[0][ElixirCompileInfo]
    return _app_info(ctx, ctx.files.beam, ctx.attr.deps) + [_run_info(ctx, compiled)] + _test_info(ctx, compiled)

elixir_app_info = rule(
    implementation = _elixir_app_info_impl,
    doc = "One compiled Elixir application as ErlangAppInfo.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "beam": attr.label_list(allow_files = True, doc = "The ebin directory."),
        "deps": attr.label_list(providers = [ErlangAppInfo], aspects = [elixir_carry_aspect], doc = "Applications this one needs at run time."),
        "erlang": attr.label_list(providers = [ErlcInputsInfo], doc = "The compile of the Erlang sources, whose modules are already in the ebin directory."),
        "extra_apps": attr.string_list(doc = "OTP application names the .app file lists on top of deps."),
        "hdrs": attr.label_list(allow_files = [".hrl"], doc = "Headers other applications may include."),
        "license_files": attr.label_list(allow_files = True, doc = "License files."),
        "priv": attr.label_list(allow_files = True, doc = "Files of the priv directory."),
        "srcs": attr.label_list(allow_files = True, doc = "Source files."),
    },
    provides = [ErlangAppInfo, ElixirRunInfo],
)

def elixir_app(name, app_name, srcs, extra_apps = [], data = [], elixirc_opts = [], erlc_opts = [], deps = [], priv = [], mix_config = [], mix_env = "", mix_exs = None, no_warn_undefined = [], target_compatible_with = None, testonly = False, tags = None, **kwargs):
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
        mix_config = mix_config,
        mix_env = mix_env,
        mix_exs = mix_exs,
        no_warn_undefined = no_warn_undefined,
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
