"""erlang_app and test_erlang_app: compile an application, write its .app file and collect it."""

load(":compile.bzl", "DEFAULT_ERLC_OPTS", "DEFAULT_TEST_ERLC_OPTS", "erlang_bytecode", _erlc_opts = "erlc_opts")
load(":erl_libs.bzl", "app_lib")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility("public")

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

def _atom(name):
    return "'" + name.replace("\\", "\\\\").replace("'", "\\'") + "'"

def _string(value):
    return "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"") + "\""

def _list(atoms):
    return "[" + ",".join([_atom(a) for a in atoms]) + "]"

def _module(f):
    return "--module=" + f.basename.removesuffix(".beam") if f.basename.endswith(".beam") else None

def _terms(args, *terms):
    for term in terms:
        args.add("--terms=" + term)

def _app_file_impl(ctx):
    app_module = ctx.attr.app_module or ctx.attr.app_name + "_app"
    if ctx.attr.modules_from_compile or any([f.is_directory for f in ctx.files.modules]):
        has_mod = ctx.attr.app_module != ""
    else:
        has_mod = app_module in [f.basename.removesuffix(".beam") for f in ctx.files.modules]
    applications = ["kernel", "stdlib"] + ctx.attr.extra_apps + [dep[ErlangAppInfo].app_name for dep in ctx.attr.deps]
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add(ctx.outputs.out, format = "--out=%s")
    args.add("--name=" + ctx.attr.app_name)
    args.add_all(ctx.files.modules, map_each = _module)
    if ctx.file.app_src:
        args.add(ctx.file.app_src, format = "--src=%s")
    else:
        if ctx.attr.app_registered and not has_mod:
            fail(str(ctx.label) + ": app_registered needs the application module " + app_module)
        _terms(
            args,
            "{registered," + _list([ctx.attr.app_name + "_sup"] + ctx.attr.app_registered if has_mod else []) + "}",
            "{env," + (ctx.attr.app_env or "[]") + "}",
        )
    if ctx.attr.app_description:
        _terms(args, "{description," + _string(ctx.attr.app_description) + "}")
    if ctx.attr.app_version:
        _terms(args, "{vsn," + _string(ctx.attr.app_version) + "}")
    args.add("--modules")
    _terms(args, "{applications," + _list(applications) + "}")
    if ctx.file.app_src:
        if ctx.attr.app_registered:
            _terms(args, "{registered," + _list(ctx.attr.app_registered) + "}")
        if ctx.attr.app_env:
            _terms(args, "{env," + ctx.attr.app_env + "}")
        if ctx.attr.app_module:
            _terms(args, "{mod,{" + _atom(app_module) + ",[]}}")
    else:
        _terms(args, "{optional_applications,[]}")
        if has_mod:
            _terms(args, "{mod,{" + _atom(app_module) + ",[]}}")
    if ctx.attr.app_extra_keys.strip():
        _terms(args, ctx.attr.app_extra_keys.strip())
    escript = ctx.attr._escript[DefaultInfo].files_to_run
    ctx.actions.run(
        mnemonic = "ErlangAppFile",
        progress_message = "Writing %{output}",
        executable = escript,
        arguments = [args],
        inputs = [ctx.file._driver] + ctx.files.app_src + [f for f in ctx.files.modules if f.is_directory],
        outputs = [ctx.outputs.out],
        tools = [escript],
        execution_requirements = {"supports-path-mapping": ""},
        toolchain = _EXEC_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

app_file = rule(
    implementation = _app_file_impl,
    doc = "Writes the .app resource file of one application from its .app.src and attributes.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "app_src": attr.label(allow_single_file = [".app.src"], doc = "The .app.src file whose keys the .app keeps."),
        "app_version": attr.string(doc = "The vsn key."),
        "app_description": attr.string(doc = "The description key."),
        "app_module": attr.string(doc = "The application callback module; defaults to <app_name>_app when that module is compiled."),
        "app_registered": attr.string_list(doc = "Registered names after <app_name>_sup."),
        "app_env": attr.string(doc = "The env key as an Erlang term."),
        "app_extra_keys": attr.string(doc = "More comma separated {Key, Value} entries."),
        "extra_apps": attr.string_list(doc = "Applications listed before those of deps."),
        "modules": attr.label_list(allow_files = True, doc = "The compiled .beam files or directories of them."),
        "modules_from_compile": attr.bool(doc = "Write an empty modules key for the compile action, which owns the ebin directory, to fill in."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications listed after extra_apps."),
        "out": attr.output(mandatory = True, doc = "The .app file."),
        "_driver": attr.label(default = Label("//erlang/private:app_file.escript"), allow_single_file = True, doc = "Writes the .app file."),
        "_escript": attr.label(default = Label("//erlang/private/tools:escript_bin"), cfg = "exec", executable = True, doc = "Runs escripts on the exec OTP."),
    },
    toolchains = [_EXEC_TOOLCHAIN_TYPE],
    provides = [DefaultInfo],
)

def _erlang_app_info_impl(ctx):
    compiled = ctx.files.app + ctx.files.beam
    runfiles = ctx.runfiles(compiled + ctx.files.priv).merge_all([dep[DefaultInfo].default_runfiles for dep in ctx.attr.deps])
    lib = app_lib(ctx, ctx.attr.app_name, ctx.files.hdrs, compiled, ctx.files.priv)
    return [
        ErlangAppInfo(
            app_name = ctx.attr.app_name,
            extra_apps = ctx.attr.extra_apps,
            include = ctx.files.hdrs,
            beam = compiled,
            beams = depset([f for f in ctx.files.beam if f.is_directory or f.extension == "beam"]),
            priv = ctx.files.priv,
            license_files = ctx.files.license_files,
            srcs = ctx.files.srcs,
            deps = flat_deps(ctx.attr.deps),
            lib_root = lib.lib_root,
            lib_runfiles_root = lib.lib_runfiles_root,
            lib = lib.lib,
        ),
        DefaultInfo(files = depset(compiled), runfiles = runfiles),
    ]

_erlang_app_info = rule(
    implementation = _erlang_app_info_impl,
    doc = "Collects one compiled application into ErlangAppInfo.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "extra_apps": attr.string_list(doc = "OTP applications the .app file lists on top of deps."),
        "hdrs": attr.label_list(allow_files = True, doc = "Headers other applications may include."),
        "app": attr.label(allow_files = [".app"], doc = "The .app file."),
        "beam": attr.label_list(allow_files = [".beam", ".appup"], doc = "The compiled modules and the .appup file."),
        "priv": attr.label_list(allow_files = True, doc = "Files of the priv directory."),
        "license_files": attr.label_list(allow_files = True, doc = "License files."),
        "srcs": attr.label_list(allow_files = True, doc = "Source files."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications needed at run time."),
    },
    provides = [ErlangAppInfo, DefaultInfo],
)

def _copy_impl(ctx):
    ctx.actions.symlink(output = ctx.outputs.out, target_file = ctx.file.src)
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

_copy = rule(
    implementation = _copy_impl,
    doc = "Places one file at another path of the package.",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = True, doc = "The file to place."),
        "out": attr.output(mandatory = True, doc = "Where it goes."),
    },
)

def _check_prebuilt(name, beam_files, erlc_opts, extras):
    if beam_files != None and erlc_opts != None:
        fail(name + ": erlc_opts cannot be combined with beam_files")
    for attr, value in extras.items():
        if value:
            fail(name + ": " + attr + " cannot be combined with beam_files, hdrs, srcs, priv or license_files")

def _app(
        test,
        name = None,
        app_name = "",
        app_version = "",
        app_description = "",
        app_module = "",
        app_registered = [],
        app_env = "",
        app_extra_keys = "",
        extra_apps = [],
        erlc_opts = None,
        extra_hdrs = [],
        extra_srcs = [],
        extra_priv = [],
        extra_license_files = [],
        build_deps = [],
        deps = [],
        runtime_deps = [],
        target_compatible_with = None,
        testonly = False,
        tags = None,
        beam_files = None,
        hdrs = None,
        srcs = None,
        priv = None,
        license_files = None):
    common = {"tags": tags, "target_compatible_with": target_compatible_with}
    if beam_files != None or hdrs != None or srcs != None or priv != None or license_files != None:
        _check_prebuilt(name, beam_files, erlc_opts, {
            "extra_hdrs": extra_hdrs,
            "extra_srcs": extra_srcs,
            "extra_priv": extra_priv,
            "extra_license_files": extra_license_files,
        })
    if erlc_opts == None:
        erlc_opts = DEFAULT_TEST_ERLC_OPTS if test else DEFAULT_ERLC_OPTS

    if beam_files == None:
        if srcs == None:
            erl = native.glob(["src/**/*.erl"], exclude = extra_srcs, allow_empty = True) + extra_srcs
            private_hdrs = native.glob(["src/**/*.hrl"], exclude = extra_hdrs, allow_empty = True)
        else:
            erl = [src for src in srcs if not src.endswith((".hrl", ".app.src"))]
            private_hdrs = [src for src in srcs if src.endswith(".hrl")]
        if hdrs == None:
            public_hdrs = native.glob(["include/**/*.hrl"], exclude = extra_hdrs, allow_empty = True) + extra_hdrs
        else:
            public_hdrs = hdrs
        srcs = erl + private_hdrs + public_hdrs
        hdrs = private_hdrs + public_hdrs if test else public_hdrs
        bytecode = "test_beam_files" if test else "beam_files"
        _erlc_opts(
            name = bytecode + "_erlc_opts",
            values = erlc_opts,
            testonly = test or testonly,
            visibility = ["//visibility:private"],
            **common
        )
        erlang_bytecode(
            name = bytecode,
            app_name = app_name,
            hdrs = private_hdrs + public_hdrs,
            srcs = erl,
            erlc_opts = ":" + bytecode + "_erlc_opts",
            dest = "test" if test else "ebin",
            deps = build_deps + deps,
            testonly = test or testonly,
            **common
        )
        beam_files = [":" + bytecode]

    app_path = "ebin/" + app_name + ".app"
    app_srcs = native.glob(["src/" + app_name + ".app.src"], allow_empty = True)
    if native.glob([app_path], allow_empty = True):
        app = app_path
    else:
        if not test:
            app_file(
                name = "app_file",
                app_name = app_name,
                app_src = app_srcs[0] if app_srcs else None,
                app_version = app_version,
                app_description = app_description,
                app_module = app_module,
                app_registered = app_registered,
                app_env = app_env,
                app_extra_keys = app_extra_keys,
                extra_apps = extra_apps,
                modules = beam_files,
                deps = deps + runtime_deps,
                out = app_path,
                testonly = testonly,
                **common
            )
        app = ":app_file"

    appup = "ebin/" + app_name + ".appup"
    appup_src = "src/" + app_name + ".appup"
    if native.glob([appup], allow_empty = True):
        beam_files = beam_files + [appup]
    elif native.glob([appup_src], allow_empty = True):
        if not test:
            _copy(name = "appup", src = appup_src, out = appup, **common)
        beam_files = beam_files + [":appup"]

    if priv == None:
        priv = native.glob(["priv/**/*"], exclude = extra_priv, allow_empty = True) + extra_priv
    if license_files == None:
        license_files = native.glob(["LICENSE*"], exclude = extra_license_files, allow_empty = True) + extra_license_files

    _erlang_app_info(
        name = name,
        app_name = app_name,
        extra_apps = extra_apps,
        hdrs = hdrs,
        app = app,
        beam = beam_files,
        priv = priv,
        license_files = license_files,
        srcs = srcs,
        deps = deps + runtime_deps,
        testonly = test or testonly,
        visibility = ["//visibility:public"],
        **common
    )

def erlang_app(name = "erlang_app", **kwargs):
    """Compiles srcs, or src/ when unset, into ebin/, writes ebin/<app_name>.app and provides ErlangAppInfo."""
    _app(False, name = name, **kwargs)

def test_erlang_app(name = "test_erlang_app", **kwargs):
    """Compiles src/ with the test options into test/ and provides ErlangAppInfo with private headers."""
    _app(True, name = name, **kwargs)
