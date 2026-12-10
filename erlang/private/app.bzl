"""erlang_app and test_erlang_app: compile an application, write its .app file and collect it."""

load(":compile.bzl", "DEFAULT_ERLC_OPTS", "DEFAULT_TEST_ERLC_OPTS", "erlang_bytecode", _erlc_opts = "erlc_opts")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility("public")

def _atom(name):
    return "'" + name.replace("\\", "\\\\").replace("'", "\\'") + "'"

def _string(value):
    return "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"") + "\""

def _list(atoms):
    return "[" + ",".join([_atom(a) for a in atoms]) + "]"

def _module(f):
    return _atom(f.basename.removesuffix(".beam")) if f.basename.endswith(".beam") else None

def _app_file_impl(ctx):
    app_module = ctx.attr.app_module or ctx.attr.app_name + "_app"
    if any([f.is_directory for f in ctx.files.modules]):
        has_mod = ctx.attr.app_module != ""
    else:
        has_mod = app_module in [f.basename.removesuffix(".beam") for f in ctx.files.modules]
    if ctx.attr.app_registered and not has_mod:
        fail(str(ctx.label) + ": app_registered needs the application module " + app_module)
    content = ctx.actions.args()
    content.set_param_file_format("multiline")
    content.add("{application," + _atom(ctx.attr.app_name) + ",[")
    content.add("{registered," + _list([ctx.attr.app_name + "_sup"] + ctx.attr.app_registered if has_mod else []) + "},")
    content.add("{env," + (ctx.attr.app_env or "[]") + "},")
    if ctx.attr.app_description:
        content.add("{description," + _string(ctx.attr.app_description) + "},")
    if ctx.attr.app_version:
        content.add("{vsn," + _string(ctx.attr.app_version) + "},")
    content.add_joined(ctx.files.modules, map_each = _module, join_with = ",", format_joined = "{modules,[%s]},", omit_if_empty = False)
    applications = ["kernel", "stdlib"] + ctx.attr.extra_apps + [dep[ErlangAppInfo].app_name for dep in ctx.attr.deps]
    keys = [
        "{applications," + _list(applications) + "}",
        "{optional_applications,[]}",
    ]
    if has_mod:
        keys.append("{mod,{" + _atom(app_module) + ",[]}}")
    if ctx.attr.app_extra_keys.strip():
        keys.append(ctx.attr.app_extra_keys.strip())
    content.add(",\n".join(keys))
    content.add("]}.")
    ctx.actions.write(ctx.outputs.out, content)
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

app_file = rule(
    implementation = _app_file_impl,
    doc = "Writes the .app resource file of one application.",
    attrs = {
        "app_name": attr.string(mandatory = True, doc = "The application name."),
        "app_version": attr.string(doc = "The vsn key."),
        "app_description": attr.string(doc = "The description key."),
        "app_module": attr.string(doc = "The application callback module; defaults to <app_name>_app when that module is compiled."),
        "app_registered": attr.string_list(doc = "Registered names after <app_name>_sup."),
        "app_env": attr.string(doc = "The env key as an Erlang term."),
        "app_extra_keys": attr.string(doc = "More comma separated {Key, Value} entries."),
        "extra_apps": attr.string_list(doc = "Applications listed before those of deps."),
        "modules": attr.label_list(allow_files = True, doc = "The compiled .beam files or directories of them."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications listed after extra_apps."),
        "out": attr.output(mandatory = True, doc = "The .app file."),
    },
    provides = [DefaultInfo],
)

def _erlang_app_info_impl(ctx):
    compiled = ctx.files.app + ctx.files.beam
    runfiles = ctx.runfiles(compiled + ctx.files.priv)
    for dep in ctx.attr.deps:
        runfiles = runfiles.merge(dep[DefaultInfo].default_runfiles)
    return [
        ErlangAppInfo(
            app_name = ctx.attr.app_name,
            extra_apps = ctx.attr.extra_apps,
            include = ctx.files.hdrs,
            beam = compiled,
            priv = ctx.files.priv,
            license_files = ctx.files.license_files,
            srcs = ctx.files.srcs,
            deps = flat_deps(ctx.attr.deps),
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

def _check_prebuilt(name, erlc_opts, extras):
    if erlc_opts != None:
        fail(name + ": erlc_opts cannot be combined with beam_files, hdrs, srcs, priv or license_files")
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
        _check_prebuilt(name, erlc_opts, {
            "extra_hdrs": extra_hdrs,
            "extra_srcs": extra_srcs,
            "extra_priv": extra_priv,
            "extra_license_files": extra_license_files,
        })
    if erlc_opts == None:
        erlc_opts = DEFAULT_TEST_ERLC_OPTS if test else DEFAULT_ERLC_OPTS

    if beam_files == None:
        erl = native.glob(["src/**/*.erl"], exclude = extra_srcs, allow_empty = True) + extra_srcs
        private_hdrs = native.glob(["src/**/*.hrl"], exclude = extra_hdrs, allow_empty = True)
        public_hdrs = native.glob(["include/**/*.hrl"], exclude = extra_hdrs, allow_empty = True) + extra_hdrs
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
    if native.glob([app_path], allow_empty = True):
        app = app_path
    else:
        if not test:
            app_file(
                name = "app_file",
                app_name = app_name,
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
    """Compiles src/ into ebin/, writes ebin/<app_name>.app and provides ErlangAppInfo."""
    _app(False, name = name, **kwargs)

def test_erlang_app(name = "test_erlang_app", **kwargs):
    """Compiles src/ with the test options into test/ and provides ErlangAppInfo with private headers."""
    _app(True, name = name, **kwargs)
