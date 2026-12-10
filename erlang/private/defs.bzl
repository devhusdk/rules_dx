"""Erlang/OTP rules: applications, bytecode, NIFs, releases, escripts and tests."""

load("@rules_cc//cc:defs.bzl", _cc_binary = "cc_binary")
load("@rules_erlang//:ct.bzl", _ct_suite_variant = "ct_suite_variant")
load("@rules_erlang//:escript.bzl", _escript_archive = "escript_archive")
load("@rules_erlang//:eunit2.bzl", _eunit = "eunit")
load("//cc:defs.bzl", _cc_library = "cc_library")
load("//cc/private:defs.bzl", "CC_COVERAGE_TRANSITION")
load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "target_is_windows", "write_native_launcher")
load("//core:cells.bzl", "cells_compatible_with")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_test_coverage")
load("//core:platform.bzl", "platforms_transition")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_executable_forward_rule", "dx_forward_data_attr", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_quality_sources", "dx_setdefaults", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_upstream_tags", "dx_wrap", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//erlang/private:beam.bzl", "beam_info")
load("//erlang/private:providers.bzl", "BeamInfo", "ErlangNifInfo", "OtpToolInfo", "flat_deps", _ErlangAppInfo = "ErlangAppInfo")
load("//erlang/private/toolchain:otp.bzl", "erlang_dirs")
load("//erlang/private/toolchain:pins.bzl", "CELLS", "OTP_DIALYZER_UNPORTED_CELLS", "OTP_NIF_UNPORTED_CELLS")
load(":app.bzl", _erlang_app = "erlang_app", _test_erlang_app = "test_erlang_app")
load(":compile.bzl", _DEFAULT_ERLC_OPTS = "DEFAULT_ERLC_OPTS", _DEFAULT_TEST_ERLC_OPTS = "DEFAULT_TEST_ERLC_OPTS", _ErlcOptsInfo = "ErlcOptsInfo", _erlang_bytecode = "erlang_bytecode", _erlc_opts = "erlc_opts")
load(":kwargs.bzl", "erlang_app_forward_kwargs", "erlang_bytecode_kwargs", "erlang_erlc_kwargs", "erlang_kwargs", "nif_library_name", "release_priv_path", _ERLANG_CELLS = "ERLANG_CELLS", _ERLANG_COMPATIBLE_WITH = "ERLANG_COMPATIBLE_WITH")
load(":xrl_yrl.bzl", _erlang_xrl_yrl = "erlang_xrl_yrl")

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

ERLANG_CELLS = _ERLANG_CELLS
ERLANG_COMPATIBLE_WITH = _ERLANG_COMPATIBLE_WITH

ErlangAppInfo = _ErlangAppInfo

ERLANG_NIF_COMPATIBLE_WITH = cells_compatible_with(CELLS, "//erlang/private/toolchain", [cell for cell in ERLANG_CELLS if cell not in OTP_NIF_UNPORTED_CELLS], "erlang")

ERLANG_DIALYZER_COMPATIBLE_WITH = cells_compatible_with(CELLS, "//erlang/private/toolchain", [cell for cell in ERLANG_CELLS if cell not in OTP_DIALYZER_UNPORTED_CELLS], "erlang")

DEFAULT_TEST_ERLC_OPTS = _DEFAULT_TEST_ERLC_OPTS

erlang_erlc_opts = _erlc_opts

erlang_xrl_yrl = _erlang_xrl_yrl

ERLANG_SOURCE_GLOBS = ["src/**/*.erl", "src/**/*.hrl", "include/**/*.hrl"]

_SPECS = [("erlang", ["erl", "hrl"])]

_EXTS = [".erl", ".hrl"]

def _beam_info(ctx, upstream):
    nifs = [nif[ErlangNifInfo] for nif in ctx.attr.nifs]
    return [ErlangNifInfo(
        libraries = depset(transitive = [nif.libraries for nif in nifs]),
        objects_lists = depset(transitive = [nif.objects_lists for nif in nifs]),
    ), beam_info(upstream, [])]

_ERLANG = dx_language_spec(what = "erlang_*", quality_specs = _SPECS, allow_files = _EXTS)

_erlang_app_forward = dx_library_forward_rule(
    _ERLANG,
    dx_forward_spec(
        extra_providers = _beam_info,
        provides = [_ErlangAppInfo, BeamInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        extra_attrs = {"nifs": attr.label_list(
            doc = "erlang_nif targets this app loads from its priv directory.",
            providers = [ErlangNifInfo],
        )},
        required_providers = [(_ErlangAppInfo, "ErlangAppInfo")],
        upstream_providers = [[_ErlangAppInfo]],
        runtime = "besteffort",
    ),
)

_erlang_bytecode_forward = dx_library_forward_rule(
    _ERLANG,
    dx_forward_spec(
        provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [],
        upstream_providers = None,
        runtime = "besteffort",
    ),
)

def otp_launch_descriptor(root, tool, archive_key = None, windows = False, version_key = None):
    """Returns the native launcher descriptor that runs `bin/<tool>` of the OTP tree at `root`."""
    lines = ["program=" + root + "/bin/" + tool + (".exe" if windows else "")]
    if archive_key:
        lines.append("path=" + archive_key)
    if windows:
        lines.append("env_default=PATH\t/dx_no_path")
    else:
        if version_key:
            lines.append("env_dir=ERL_ROOTDIR\t" + version_key)
        lines.append("env_default=HOME\t/tmp")
    return "\n".join(lines) + "\n"

def otp_tool_binary_impl(ctx):
    """Implements `otp_tool_binary`: a launcher for one `bin/<tool>` of the resolved OTP tree."""
    (_, _, erlang_runfiles) = erlang_dirs(ctx)
    root = ctx.toolchains[_EXEC_TOOLCHAIN_TYPE].otpinfo.version_file
    version_key = runfiles_path(ctx.workspace_name, root.short_path)
    otp_root = version_key.rpartition("/")[0]
    script = ctx.file.script
    script_key = runfiles_path(ctx.workspace_name, script.short_path) if script else None
    script_runfiles = ctx.runfiles([script]) if script else ctx.runfiles()
    launcher, _, launcher_runfiles = write_native_launcher(ctx, otp_launch_descriptor(otp_root, ctx.attr.tool, script_key, target_is_windows(ctx), version_key))
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = launcher_runfiles.merge(erlang_runfiles).merge(script_runfiles)),
        OtpToolInfo(files = erlang_runfiles.files),
    ]

_NATIVE_SUFFIXES = (".so", ".dylib", ".dll")

def native_priv_files(paths):
    """Returns the entries of `paths` that are shared libraries."""
    return [p for p in paths if p.endswith(_NATIVE_SUFFIXES)]

def escript_nif_message(label, offenders):
    """Returns the error for an escript that bundles native libraries; offenders are (app, path) pairs."""
    lines = ["  " + app + ": " + path for (app, path) in offenders]
    return (
        label + ": an escript archive cannot bundle NIFs, code:priv_dir/1 fails inside the archive, so load_nif cannot find the library:\n" +
        "\n".join(lines) +
        "\na NIF cannot load from an escript archive; ship the app in a release or run it with erlang_app"
    )

def _check_escript_without_nifs(ctx):
    """Fails when an app bundled into the escript ships a native library."""
    offenders = []
    for app in ctx.attr.apps + flat_deps(ctx.attr.apps):
        name = app[_ErlangAppInfo].app_name
        paths = [f.short_path for f in app[_ErlangAppInfo].priv]
        if ErlangNifInfo in app:
            paths += [f.short_path for f in app[ErlangNifInfo].libraries.to_list()]
        for path in sorted(depset(native_priv_files(paths)).to_list()):
            offenders.append((name, path))
    if offenders:
        fail(escript_nif_message(str(ctx.label), offenders))

def _escript_binary_impl(ctx):
    _check_escript_without_nifs(ctx)
    archive = ctx.attr.upstream[DefaultInfo].files_to_run.executable
    otp = ctx.toolchains[_RUNTIME_TOOLCHAIN_TYPE].otpinfo
    erlang_runfiles = ctx.runfiles(transitive_files = depset([otp.version_file], transitive = [otp.tree]))
    root = otp.version_file
    version_key = runfiles_path(ctx.workspace_name, root.short_path)
    otp_root = version_key.rpartition("/")[0]
    archive_key = runfiles_path(ctx.workspace_name, archive.short_path)
    launcher, _, launcher_runfiles = write_native_launcher(ctx, otp_launch_descriptor(otp_root, "escript", archive_key, target_is_windows(ctx), version_key))
    runfiles = launcher_runfiles.merge(ctx.runfiles([archive])).merge(erlang_runfiles)
    for dep in ctx.attr.data:
        runfiles = runfiles.merge(dep[DefaultInfo].default_runfiles)
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = dep[DefaultInfo].files))
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], dependency_attributes = ["upstream"]),
        dx_quality_sources(ctx.files.srcs, _SPECS, str(ctx.label)),
    ]

_escript_binary = rule(
    implementation = _escript_binary_impl,
    doc = "Runs one escript archive on the resolved OTP runtime.",
    executable = True,
    attrs = dict({
        "srcs": attr.label_list(allow_files = _EXTS, doc = "Direct Erlang sources owned by this binary."),
        "upstream": attr.label(executable = True, cfg = "target", mandatory = True, doc = "The rules_erlang escript archive."),
        "apps": attr.label_list(providers = [_ErlangAppInfo], doc = "The apps bundled into the archive; none may ship a NIF."),
    }, **dict(NATIVE_LAUNCHER_ATTRS, **dx_forward_data_attr())),
    provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)

def lcov_apps_dirs(short_paths):
    """Returns the COVERDATA_TO_LCOV_APPS_DIRS value for `<root>/<app>/src/<mod>.erl` paths."""
    roots = {}
    for path in short_paths:
        parts = path.split("/")
        if len(parts) < 4 or not path.endswith(".erl") or parts[-2] != "src":
            continue
        roots["/".join(parts[:-3])] = True
    return ":".join(sorted(roots.keys()))

def _erlang_test_coverage(ctx, upstream):
    """Returns coverage providers that put app sources where coverdata_to_lcov looks."""
    seen = {}
    objects_lists = {}
    for app in ctx.attr.apps + flat_deps(ctx.attr.apps):
        for f in app[ErlangAppInfo].srcs:
            if f.path.endswith(".erl") and f.owner != None and f.owner.repo_name == "":
                seen[f] = True
        if ErlangNifInfo in app:
            for f in app[ErlangNifInfo].objects_lists.to_list():
                objects_lists[f] = True
    sources = sorted(seen.keys(), key = lambda f: f.short_path)
    metadata = list(sources)
    native = None
    if objects_lists:
        native = dx_native_test_coverage(ctx, upstream)
        metadata += sorted(objects_lists.keys(), key = lambda f: f.short_path)
        metadata += native.instrumented.metadata_files.to_list()
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream", "apps"],
        metadata_files = metadata,
    )
    env = {}
    dirs = lcov_apps_dirs([f.short_path for f in sources])
    if dirs:
        env["COVERDATA_TO_LCOV_APPS_DIRS"] = dirs
    if native != None:
        for key in ["CC_CODE_COVERAGE_SCRIPT", "LLVM_COV", "LLVM_PROFDATA"]:
            env[key] = native.env.environment[key]
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = None,
    )

_erlang_forward_test = dx_executable_forward_rule(
    _ERLANG,
    "test",
    dx_forward_spec(
        toolchains = dx_native_coverage_toolchains(),
        extra_attrs = dx_lcov_merger_attr() | dx_native_coverage_attrs() | {"apps": attr.label_list(
            doc = "Erlang app targets whose sources feed test coverage.",
            providers = [_ErlangAppInfo],
        )},
        coverage_providers = _erlang_test_coverage,
    ),
)

def ct_suite_source(suite_name):
    """Returns the source file one Common Test suite compiles."""
    return "test/" + suite_name + ".erl"

def _is_label(entry):
    return entry.startswith(":") or entry.startswith("//") or entry.startswith("@")

def _listed(kwargs, attrs):
    entries = []
    for attr in attrs:
        if type(kwargs.get(attr)) == "list":
            entries += kwargs[attr]
    return entries

def app_sources(kwargs, glob = None):
    """Returns the source files one erlang_app owns for its attributes."""
    if kwargs.get("srcs") != None:
        return _listed(kwargs, ["srcs", "hdrs"])
    if kwargs.get("beam_files") != None:
        return []
    glob = glob if glob != None else native.glob
    excluded = [entry for entry in _listed(kwargs, ["extra_srcs", "extra_hdrs"]) if not _is_label(entry)]
    return glob(ERLANG_SOURCE_GLOBS, exclude = excluded, allow_empty = True)

def _app(upstream_macro, defaults, name, testonly, visibility, kwargs):
    kwargs = erlang_erlc_kwargs(kwargs, defaults, test = testonly)
    tags = kwargs.pop("tags", None)
    nifs = kwargs.pop("nifs", [])
    if nifs:
        if kwargs.get("srcs") != None:
            extra = kwargs.pop("extra_priv", [])
            kwargs["priv"] = native.glob(["priv/**/*"], exclude = [e for e in extra if not _is_label(e)], allow_empty = True) + extra + nifs
        else:
            kwargs["extra_priv"] = list(kwargs.get("extra_priv", [])) + nifs
    owned = app_sources(kwargs)
    upstream_macro(name = name + "_upstream", testonly = testonly, tags = dx_upstream_tags(tags), **kwargs)
    forward_kwargs = erlang_app_forward_kwargs(testonly, nifs, tags, kwargs)
    _erlang_app_forward(
        name = name,
        upstream = ":" + name + "_upstream",
        srcs = owned,
        visibility = visibility,
        **forward_kwargs
    )

def nif_priv_path(name, windows = False):
    """Returns the package-relative path one NIF library is placed at."""
    return "priv/" + name + (".dll" if windows else ".so")

def nif_linkopt_cases(version_script):
    """Returns the select cases for the link options a NIF shared library needs."""
    return {
        str(Label("@platforms//os:linux")): ["-Wl,--version-script=$(execpath " + version_script + ")"],
        str(Label("@platforms//os:macos")): ["-Wl,-undefined,dynamic_lookup", "-Wl,-exported_symbol,_nif_init"],
        str(Label("@platforms//os:windows")): [],
        "//conditions:default": [],
    }

_X64_WINDOWS = str(Label("//erlang/private:windows_x86_64"))
_EXTRA_EXECUTION_PLATFORMS = "//command_line_option:extra_execution_platforms"

def _x64_windows_impl(settings, _attr, _platforms):
    return {_EXTRA_EXECUTION_PLATFORMS: settings[_EXTRA_EXECUTION_PLATFORMS] + [_X64_WINDOWS]}

_x64_windows = platforms_transition(
    _x64_windows_impl,
    inputs = [_EXTRA_EXECUTION_PLATFORMS],
    outputs = [_EXTRA_EXECUTION_PLATFORMS],
    platforms = lambda _attr, _current: [_X64_WINDOWS],
)

def _nif_x64_lib_impl(ctx):
    return [DefaultInfo(files = ctx.attr.lib[0][DefaultInfo].files)]

_nif_x64_lib = rule(
    implementation = _nif_x64_lib_impl,
    doc = "Builds a NIF library for x64 Windows, the architecture of the OTP that windows_arm64 runs under emulation.",
    attrs = {"lib": attr.label(doc = "Shared library target to rebuild for x64 Windows.", mandatory = True, cfg = _x64_windows)},
)

def _erlang_nif_impl(ctx):
    wanted = nif_library_name(ctx.label.name)
    libraries = [f for f in ctx.attr.lib[0][DefaultInfo].files.to_list() if f.basename == wanted]
    if len(libraries) != 1:
        fail(str(ctx.label) + ": lib must build exactly one " + wanted)
    library = libraries[0]
    placed = ctx.actions.declare_file(nif_priv_path(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = placed, target_file = library)
    objects = ctx.actions.declare_file(ctx.label.name + "_runtime_objects_list.txt")
    ctx.actions.write(objects, placed.short_path + "\n")
    return [
        DefaultInfo(files = depset([placed]), runfiles = ctx.runfiles([placed])),
        ErlangNifInfo(libraries = depset([placed]), objects_lists = depset([objects])),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["lib"]),
    ]

_erlang_nif = rule(
    implementation = _erlang_nif_impl,
    doc = "Places one shared library at <package>/priv/<name>.so (.dll on Windows) for an erlang_app to load.",
    attrs = {
        "lib": attr.label(
            mandatory = True,
            cfg = CC_COVERAGE_TRANSITION,
            doc = "The shared library built from the NIF sources.",
        ),
        "_windows_os": attr.label(default = Label("@platforms//os:windows")),
    },
    provides = [DefaultInfo, ErlangNifInfo, InstrumentedFilesInfo],
)

def erlang_nif(name, srcs, hdrs = [], deps = None, copts = [], visibility = None, **kwargs):
    """Builds a NIF shared library from declared C or C++ sources and places it at priv/<name>.so (.dll on Windows)."""
    deps = deps or []
    if "/" in name:
        fail("erlang_nif " + name + ": the name is a file name, not a path")
    kwargs = dx_language_kwargs(kwargs, [], ERLANG_NIF_COMPATIBLE_WITH)
    compatible = kwargs["target_compatible_with"]
    tags = kwargs.get("tags", None)
    testonly = kwargs.get("testonly", False)
    c_name = "_" + name + "_c"
    so_name = nif_library_name(name)
    x64_name = "_lib" + name + "_x64"
    _cc_library(
        name = c_name,
        srcs = srcs,
        hdrs = hdrs,
        deps = deps + [Label("@dx_erlang_toolchains//:erl_nif")],
        copts = copts,
        alwayslink = True,
        visibility = ["//visibility:private"],
        **kwargs
    )
    _cc_binary(
        name = so_name,
        deps = [":" + c_name],
        linkshared = True,
        linkopts = select(nif_linkopt_cases(str(Label("//erlang/private:nif_exports.lds")))),
        additional_linker_inputs = select({
            Label("@platforms//os:windows"): [],
            "//conditions:default": [Label("//erlang/private:nif_exports.lds")],
        }),
        tags = tags,
        testonly = testonly,
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
    )
    _nif_x64_lib(
        name = x64_name,
        lib = ":" + so_name,
        tags = (tags or []) + ["manual"],
        testonly = testonly,
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
    )
    _erlang_nif(
        name = name,
        lib = select({
            Label("//erlang/private/toolchain:cell_windows_arm64"): ":" + x64_name,
            "//conditions:default": ":" + so_name,
        }),
        tags = tags,
        testonly = testonly,
        target_compatible_with = compatible,
        visibility = visibility,
    )

def _package_path(label):
    root = label.repo_root.replace("external/", "../", 1)
    return "/".join([part for part in [root, label.package] if part])

def _erlang_release_impl(ctx):
    apps = []
    for app in ctx.attr.apps + flat_deps(ctx.attr.apps):
        if app[_ErlangAppInfo].app_name not in [a[_ErlangAppInfo].app_name for a in apps]:
            apps.append(app)
    out = ctx.actions.declare_directory(ctx.label.name)
    inputs = []
    args = ctx.actions.args()
    args.add("release_tree")
    args.add(out.path)
    for app in apps:
        info = app[_ErlangAppInfo]
        base = "lib/" + info.app_name
        args.add_all(["--dir", base + "/ebin", "--dir", base + "/priv"])
        for f in info.beam:
            inputs.append(f)
            args.add_all(["--copy", f.path, base + "/ebin" if f.is_directory else base + "/ebin/" + f.basename])
        placed = {}
        for f in info.priv:
            placed[release_priv_path(_package_path(app.label), f.short_path)] = f
        if ErlangNifInfo in app:
            for f in app[ErlangNifInfo].libraries.to_list():
                placed[f.basename] = f
        for rel, f in placed.items():
            inputs.append(f)
            args.add_all(["--copy", f.path, base + "/priv/" + rel])
    ctx.actions.run(
        inputs = inputs,
        outputs = [out],
        executable = ctx.executable._release_tree,
        arguments = [args],
        env = {"PATH": "/dx_no_path"},
        mnemonic = "ErlangRelease",
        toolchain = None,
        progress_message = "Assembling Erlang release %{label}",
    )
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles([out]))]

erlang_release = rule(
    implementation = _erlang_release_impl,
    doc = "Assembles a release tree with lib/<app>/ebin and lib/<app>/priv, carrying each app's NIF libraries in priv.",
    attrs = {
        "apps": attr.label_list(
            mandatory = True,
            providers = [_ErlangAppInfo],
            doc = "erlang_app targets to include, with their dependencies.",
        ),
        "_release_tree": attr.label(default = Label("@dx_prebuilt//dx:release_tree"), executable = True, cfg = "exec"),
    },
    provides = [DefaultInfo],
)

def erlang_app(name = "erlang_app", visibility = None, testonly = False, **kwargs):
    """Compiles one Erlang application from src/ and include/ and writes its .app file."""
    _app(_erlang_app, _DEFAULT_ERLC_OPTS, name, testonly, visibility, kwargs)

def erlang_test_app(name = "test_erlang_app", visibility = None, **kwargs):
    """Compiles one Erlang application with the test erlc options, for its tests."""
    _app(_test_erlang_app, _DEFAULT_TEST_ERLC_OPTS, name, True, visibility, kwargs)

def _warning_erlc_opts_impl(ctx):
    base = ctx.attr.base[_ErlcOptsInfo].values if ctx.attr.base else []
    return [_ErlcOptsInfo(values = [opt for opt in base if opt != "-Werror"] + ctx.attr.values)]

_warning_erlc_opts = rule(
    implementation = _warning_erlc_opts_impl,
    doc = "The erlc options of base without -Werror, followed by values.",
    attrs = {
        "base": attr.label(providers = [_ErlcOptsInfo], doc = "The erlc_opts target the build named."),
        "values": attr.string_list(doc = "Options added after those of base."),
    },
    provides = [_ErlcOptsInfo],
)

def erlang_bytecode(name, srcs, visibility = None, **kwargs):
    """Compiles Erlang sources to .beam files with erlc."""
    kwargs, base, flag = erlang_bytecode_kwargs(kwargs)
    _warning_erlc_opts(
        name = name + "_erlc_opts",
        base = base,
        values = flag,
        testonly = kwargs.get("testonly", None),
        tags = ["manual"],
        visibility = ["//visibility:private"],
    )
    kwargs["erlc_opts"] = ":" + name + "_erlc_opts"
    dx_wrap(name, _erlang_bytecode, _erlang_bytecode_forward, srcs, visibility = visibility, **kwargs)

def erlang_escript_archive(name, visibility = None, **kwargs):
    """Thin wrapper over rules_erlang escript_archive."""
    kwargs = erlang_kwargs(kwargs)
    srcs = kwargs.get("srcs", [])
    data = kwargs.pop("data", None)
    _escript_archive(name = name + "_upstream", **dx_binary_upstream_kwargs(kwargs, srcs))
    _escript_binary(
        name = name,
        upstream = ":" + name + "_upstream",
        apps = [kwargs["app"]] if kwargs.get("app") else [],
        srcs = srcs,
        data = data,
        visibility = visibility,
        **dx_binary_forward_kwargs(kwargs)
    )

def erlang_eunit_test(name = "eunit", *, visibility = None, **kwargs):
    """Thin wrapper over the rules_erlang eunit test. target and deps are the apps under test."""
    kwargs = erlang_kwargs(kwargs)
    target = kwargs.get("target")
    apps = ([target] if target else []) + (kwargs.get("deps") or [])
    dx_wrap_test(name, _eunit, _erlang_forward_test, None, visibility = visibility, extra_forward_kwargs = {"apps": apps}, **kwargs)

LOCAL_NODE_ARGS = ["-sname", "undefined", "-start_epmd", "false"]

def ct_run_args(extra_args):
    """Returns ct_run arguments that keep a suite off the shared epmd unless it names its node."""
    if type(extra_args) != "list":
        return LOCAL_NODE_ARGS + extra_args
    words = " ".join(extra_args).split(" ")
    if "-sname" in words or "-name" in words:
        return extra_args
    return LOCAL_NODE_ARGS + extra_args

def _ct_suite_bytecode(suite, kwargs):
    """Compiles test/<suite>.erl, popping the compile attributes from kwargs."""
    bytecode = suite + "_beam_files"
    common = {"target_compatible_with": kwargs.get("target_compatible_with"), "testonly": True}
    _erlc_opts(name = bytecode + "_erlc_opts", values = kwargs.pop("erlc_opts"), visibility = ["//visibility:private"], **common)
    _erlang_bytecode(
        name = bytecode,
        srcs = [ct_suite_source(suite)] + kwargs.pop("additional_srcs", []),
        hdrs = native.glob(["include/*.hrl", "src/*.hrl"] + kwargs.pop("additional_hdrs", []), allow_empty = True),
        erlc_opts = ":" + bytecode + "_erlc_opts",
        dest = "test",
        deps = [":test_erlang_app"] + (kwargs.get("deps") or []),
        **common
    )

def erlang_ct_suite_test(name, *, suite_name = "", visibility = None, **kwargs):
    """Compiles test/<suite_name>.erl and runs it as a Common Test suite."""
    kwargs = erlang_erlc_kwargs(kwargs, _DEFAULT_TEST_ERLC_OPTS, test = True)
    suite = suite_name if suite_name != "" else name
    kwargs["ct_run_extra_args"] = ct_run_args(kwargs.get("ct_run_extra_args", []))

    kwargs = dx_setdefaults(kwargs, {"auto_sname": False})
    upstream = dx_test_upstream_kwargs(kwargs)
    _ct_suite_bytecode(suite, upstream)
    _ct_suite_variant(name = name + "_upstream", suite_name = suite, **upstream)
    _erlang_forward_test(
        name = name,
        testonly = True,
        upstream = ":" + name + "_upstream",
        srcs = [ct_suite_source(suite)],
        apps = [":test_erlang_app"] + (kwargs.get("deps") or []) + (kwargs.get("runtime_deps") or []),
        visibility = visibility,
        **dx_test_forward_kwargs(kwargs)
    )

_erlang_benchmark_lib = dx_private_dep_rule(
    Label("//erlang/private/bench:erlang_app"),
    [_ErlangAppInfo, BeamInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OutputGroupInfo],
    "Provides the dx_bench app erlang_bench loads.",
)

def erlang_bench(name, *, suite_name = "", tags = None, runtime_deps = None, **kwargs):
    """ct_suite run by dx bench: dx_bench:run in the suite runs erlperf and writes dx-bench.json."""
    _erlang_benchmark_lib(
        name = name + "_dx_bench",
        testonly = True,
        tags = dx_upstream_tags(tags),
        visibility = ["//visibility:private"],
    )
    erlang_ct_suite_test(
        name = name,
        suite_name = suite_name,
        tags = merge_tags(tags, "dx-bench"),
        runtime_deps = (runtime_deps or []) + [":" + name + "_dx_bench"],
        **with_default_size(kwargs)
    )
