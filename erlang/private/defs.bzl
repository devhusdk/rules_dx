"""Erlang/OTP rules: applications, bytecode, NIFs, releases, escripts and tests."""

load("@rules_cc//cc:defs.bzl", _cc_binary = "cc_binary")
load("//cc:defs.bzl", _cc_library = "cc_library")
load("//cc/private:defs.bzl", "CC_COVERAGE_TRANSITION")
load("//cli/launcher:defs.bzl", "ImageLaunchInfo", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:entry.bzl", "dx_rejection", "dx_require_plain_list", "dx_require_srcs")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test", "dx_public_tags")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_tool_env", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:platform.bzl", "LIBRARY_PLATFORMS_ATTRS", "PLATFORMS_ATTRS", "check_library_min_os", "moved_platform_transition", "platforms_transition")
load("//core:platform_key.bzl", "SHARED_LIBRARY_SUFFIXES", "on_windows", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_declare_checked", "dx_declare_library", "dx_executable_forward_rule", "dx_forward_data_attr", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_platform_kwargs", "dx_private_dep_rule", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_split_output_kwargs", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_upstream_tags", "dx_with_tag", "dx_without_platform_kwargs", "dx_wrap")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//erlang/private:beam.bzl", "NIFS_ATTR", "beam_providers")
load("//erlang/private:providers.bzl", "BeamInfo", "ErlangNifInfo", "OtpToolInfo", "flat_deps", _ErlangAppInfo = "ErlangAppInfo")
load("//erlang/private/quality:checks.bzl", "ERLANG_CHECKS", "ERLANG_SOURCE_SPECS")
load("//erlang/private/toolchain:otp.bzl", "otp_runfiles")
load("//tools/docs/beam:aspect.bzl", "BEAM_DOCS_ATTRS", "beam_library_docs")
load(":app.bzl", _erlang_app = "erlang_app", _erlang_test_app = "erlang_test_app")
load(":binary.bzl", _erlang_binary = "erlang_binary")
load(":compile.bzl", "DEFAULT_TEST_ERLC_OPTS", _DEFAULT_ERLC_OPTS = "DEFAULT_ERLC_OPTS", _ErlcOptsInfo = "ErlcOptsInfo", _erlang_bytecode = "erlang_bytecode", _erlc_opts = "erlc_opts", _module_name = "module_name")
load(":ct.bzl", _ct_test = "ct_test")
load(":escript.bzl", _escript_archive = "escript_archive")
load(":eunit.bzl", _eunit_test = "eunit_test")
load(":kwargs.bzl", "beam_app_forward_kwargs", "erlang_bytecode_kwargs", "erlang_erlc_kwargs", "erlang_kwargs", "is_label", "nif_priv", "release_priv_path", _ERLANG_COMPATIBLE_WITH = "ERLANG_COMPATIBLE_WITH")
load(":launch.bzl", "escript_image_lines", "otp_launch_descriptor")
load(":xrl_yrl.bzl", _erlang_xrl_yrl = "erlang_xrl_yrl")

visibility("public")

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

ERLANG_COMPATIBLE_WITH = _ERLANG_COMPATIBLE_WITH

ErlangAppInfo = _ErlangAppInfo

erlang_erlc_opts = _erlc_opts

erlang_xrl_yrl = _erlang_xrl_yrl

erlang_binary = _erlang_binary

ERLANG_SOURCE_GLOBS = ["src/**/*.erl", "src/**/*.hrl", "include/**/*.hrl"]

_EXTS = [".erl", ".hrl"]

_ERLANG = dx_language_spec(what = "erlang_*", quality_specs = ERLANG_SOURCE_SPECS, allow_files = _EXTS)

_erlang_app_forward = dx_library_forward_rule(
    _ERLANG,
    dx_forward_spec(
        extra_providers = beam_providers,
        provides = [_ErlangAppInfo, BeamInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        extra_attrs = BEAM_DOCS_ATTRS | NIFS_ATTR,
        required_providers = [(_ErlangAppInfo, "ErlangAppInfo")],
        upstream_providers = [[_ErlangAppInfo]],
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

_erlang_bytecode_forward = dx_library_forward_rule(
    _ERLANG,
    dx_forward_spec(
        provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [],
        upstream_providers = None,
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

def otp_tool_binary_impl(ctx):
    """Implements `otp_tool_binary`: a launcher for one `bin/<tool>` of the resolved OTP tree."""
    erlang_runfiles = otp_runfiles(ctx)
    root = ctx.toolchains[_EXEC_TOOLCHAIN_TYPE].otpinfo.version_file
    version_key = runfiles_path(ctx.workspace_name, root.short_path)
    otp_root = version_key.rpartition("/")[0]
    launcher, _, launcher_runfiles = write_native_launcher(ctx, otp_launch_descriptor(otp_root, ctx.attr.tool, None, target_is_windows(ctx), version_key))
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = launcher_runfiles.merge(erlang_runfiles)),
        OtpToolInfo(files = erlang_runfiles.files),
    ]

def native_priv_files(paths):
    """Returns the entries of `paths` that are shared libraries."""
    return [p for p in paths if p.endswith(SHARED_LIBRARY_SUFFIXES)]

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
    data_runfiles = [
        runfiles
        for dep in ctx.attr.data
        for runfiles in (dep[DefaultInfo].default_runfiles, ctx.runfiles(transitive_files = dep[DefaultInfo].files))
    ]
    runfiles = launcher_runfiles.merge_all([ctx.runfiles([archive]), erlang_runfiles] + data_runfiles)
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        ImageLaunchInfo(
            interpreter = otp_root + "/bin/escript",
            lines = escript_image_lines(otp_root, version_key, archive_key),
        ),
        dx_run_environment(ctx, None),
        coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], dependency_attributes = ["upstream"]),
        dx_quality_sources(ctx.files.srcs, ERLANG_SOURCE_SPECS, str(ctx.label)),
    ]

_escript_binary = rule(
    implementation = _escript_binary_impl,
    doc = "Runs one escript archive on the resolved OTP runtime.",
    executable = True,
    cfg = moved_platform_transition(),
    attrs = dict({
        "srcs": attr.label_list(allow_files = _EXTS, doc = "Direct Erlang sources owned by this binary."),
        "upstream": attr.label(executable = True, cfg = "target", mandatory = True, doc = "The escript archive."),
        "apps": attr.label_list(providers = [_ErlangAppInfo], doc = "The apps bundled into the archive; none may ship a NIF."),
    }, **(NATIVE_LAUNCHER_ATTRS | dx_forward_data_attr() | dx_run_env_attrs() | PLATFORMS_ATTRS)),
    provides = [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)

def lcov_sources(files):
    """Returns the paths that coverage reports name the app modules by, one per line."""
    return "".join([("" if f.is_source else "bazel-bin/") + f.short_path + "\n" for f in files])

def _erlang_test_coverage(ctx, upstream):
    """Returns coverage providers that list the app sources for coverdata_to_lcov."""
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
    listing = ctx.actions.declare_file(ctx.label.name + ".coverage_sources")
    ctx.actions.write(listing, lcov_sources(sources))
    env = {"COVERDATA_TO_LCOV_SOURCES": listing.short_path}
    if native != None:
        env.update(dx_native_coverage_tool_env(native.env.environment))
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles([listing]),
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
        coverage_tools = dx_native_coverage_tools(),
    ),
)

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
    excluded = [entry for entry in _listed(kwargs, ["extra_srcs", "extra_hdrs"]) if not is_label(entry)]
    return glob(ERLANG_SOURCE_GLOBS, exclude = excluded, allow_empty = True)

TEST_APP_SUFFIX = "_test_app"

_OUTPUTS = {"docs": beam_library_docs}

def _declare_app(upstream_macro, defaults, name, testonly, visibility, kwargs):
    options, kwargs = dx_split_output_kwargs(_OUTPUTS, kwargs)
    kwargs = erlang_erlc_kwargs(kwargs, defaults, test = testonly)
    tags = kwargs.pop("tags", None)
    nifs = kwargs.pop("nifs", [])
    if nifs:
        if kwargs.get("srcs") != None:
            kwargs["priv"] = nif_priv(kwargs, nifs)
            kwargs.pop("extra_priv", None)
        else:
            kwargs["extra_priv"] = list(kwargs.get("extra_priv", [])) + nifs
    owned = app_sources(kwargs)
    forward_kwargs = beam_app_forward_kwargs(testonly, nifs, tags, kwargs)
    kwargs.pop("deprecation", None)
    upstream_macro(name = name + "_upstream", testonly = testonly, tags = dx_upstream_tags(tags), **dx_without_platform_kwargs(kwargs))
    dx_declare_library(
        _erlang_app_forward,
        name = name,
        checks = ERLANG_CHECKS,
        outputs = None if testonly else _OUTPUTS,
        upstream = ":" + name + "_upstream",
        srcs = owned,
        visibility = visibility,
        **(forward_kwargs | options),
    )

def nif_priv_path(name, windows = False):
    """Returns the package-relative path one NIF library is placed at."""
    return "priv/" + name + (".dll" if windows else ".so")

def nif_linkopts(version_script):
    """Returns the select of link options a NIF shared library needs."""
    return select({
        "//conditions:default": [],
        Label("@platforms//os:linux"): ["-Wl,--version-script=$(execpath " + version_script + ")"],
        Label("@platforms//os:macos"): ["-Wl,-undefined,dynamic_lookup", "-Wl,-exported_symbol,_nif_init"],
    })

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
    return [DefaultInfo(files = ctx.attr.lib[0][DefaultInfo].files, runfiles = ctx.attr.lib[0][DefaultInfo].default_runfiles)]

_nif_x64_lib = rule(
    implementation = _nif_x64_lib_impl,
    doc = "Builds a NIF library for x64 Windows, the architecture of the OTP that windows_arm64 runs under emulation.",
    attrs = {"lib": attr.label(doc = "Shared library target to rebuild for x64 Windows.", mandatory = True, cfg = _x64_windows)},
)

def _erlang_nif_impl(ctx):
    check_library_min_os(ctx)
    libraries = [f for f in ctx.attr.lib[0][DefaultInfo].files.to_list() if f.extension == "so"]
    if len(libraries) != 1:
        fail(str(ctx.label) + ": lib must build exactly one .so file")
    library = libraries[0]
    placed = ctx.actions.declare_file(nif_priv_path(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = placed, target_file = library)
    objects = ctx.actions.declare_file(ctx.label.name + "_runtime_objects_list.txt")
    ctx.actions.write(objects, placed.short_path + "\n")
    return [
        DefaultInfo(files = depset([placed]), runfiles = ctx.runfiles([placed]).merge(ctx.attr.lib[0][DefaultInfo].default_runfiles)),
        ErlangNifInfo(libraries = depset([placed]), objects_lists = depset([objects])),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["lib"]),
    ]

_erlang_nif = rule(
    implementation = _erlang_nif_impl,
    doc = "Places one shared library at <package>/priv/<name>.so (.dll on Windows) for an erlang_app to load.",
    cfg = moved_platform_transition(library = True),
    attrs = LIBRARY_PLATFORMS_ATTRS | {
        "lib": attr.label(
            mandatory = True,
            cfg = CC_COVERAGE_TRANSITION,
            doc = "The shared library built from the NIF sources.",
        ),
        "_windows_os": windows_os_attr(),
    },
    provides = [DefaultInfo, ErlangNifInfo, InstrumentedFilesInfo],
)

def erlang_nif_rejection(name):
    """Returns the rejection for a NIF whose name is a path, or None."""
    return dx_rejection("erlang_nif", name, "needs a file name as its name, not a path.") if "/" in name else None

def erlang_nif(name, srcs, hdrs = [], deps = None, copts = [], visibility = None, **kwargs):
    """Builds a NIF shared library from declared C or C++ sources and places it at priv/<name>.so (.dll on Windows)."""
    deps = deps or []
    rejection = erlang_nif_rejection(name)
    if rejection != None:
        fail(rejection)
    kwargs = dx_language_kwargs(kwargs, ERLANG_COMPATIBLE_WITH)
    compatible = kwargs["target_compatible_with"]
    tags = kwargs.get("tags", None)
    testonly = kwargs.get("testonly", False)
    platform_kwargs = dx_platform_kwargs(kwargs)
    c_name = "_" + name + "_c"
    so_name = "_lib" + name + ".so"
    x64_name = "_lib" + name + "_x64"
    _cc_library(
        name = c_name,
        srcs = srcs,
        hdrs = hdrs,
        deps = deps + [Label("@dx_erlang_toolchains//:erl_nif")],
        copts = copts,
        alwayslink = True,
        visibility = ["//visibility:private"],
        **({key: value for key, value in kwargs.items() if key != "platforms"} | {"tags": dx_public_tags(name, tags)}),
    )
    _cc_binary(
        name = so_name,
        deps = [":" + c_name + "_upstream"] + select({
            Label("//erlang/private:nif_llvm_profiles"): [Label("//erlang/private:nif_profile_name")],
            "//conditions:default": [],
        }),
        linkshared = True,
        linkopts = nif_linkopts(str(Label("//erlang/private:nif_exports.lds"))),
        additional_linker_inputs = on_windows([], [Label("//erlang/private:nif_exports.lds")]),
        tags = dx_with_tag(tags, "manual") if "min_os" in platform_kwargs else tags,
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
    dx_declare_library(
        _erlang_nif,
        name = name,
        lib = select({
            Label("//erlang/private/toolchain:cell_windows_arm64"): ":" + x64_name,
            "//conditions:default": ":" + so_name,
        }),
        tags = tags,
        testonly = testonly,
        deprecation = kwargs.get("deprecation"),
        visibility = visibility,
        **platform_kwargs,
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

def _test_opts(kwargs):
    """Returns the kwargs of an app for its test variant, with TEST defined on top of its own erlc_opts."""
    if kwargs.get("erlc_opts") == None:
        return kwargs
    return kwargs | {"erlc_opts": kwargs["erlc_opts"] + ["-DTEST=1"]}

def erlang_app(name, app_name = None, visibility = None, testonly = False, **kwargs):
    """Compiles the application app_name, by default name, from src/ and include/, and writes its .app file. Tests use <name>_test_app, the same app built with TEST defined."""
    kwargs["app_name"] = app_name or name
    _declare_app(_erlang_app, _DEFAULT_ERLC_OPTS, name, testonly, visibility, kwargs)
    test_kwargs = _test_opts(kwargs) | {"tags": dx_with_tag(kwargs.get("tags"), "no-docs")}
    _declare_app(_erlang_test_app, DEFAULT_TEST_ERLC_OPTS, name + TEST_APP_SUFFIX, True, visibility, test_kwargs)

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

def erlang_bytecode_rejection(name, outs, dest):
    """Returns the rejection for bytecode that sets both or neither of outs and dest, or None."""
    if (outs == None) == (dest == None):
        return dx_rejection("erlang_bytecode", name, "needs exactly one of outs and dest.")
    return None

def erlang_bytecode(name, srcs, visibility = None, **kwargs):
    """Compiles Erlang sources to .beam files with erlc."""
    dx_require_srcs("erlang_bytecode", name, srcs)
    rejection = erlang_bytecode_rejection(name, kwargs.get("outs"), kwargs.get("dest"))
    if rejection != None:
        fail(rejection)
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
    dx_wrap(name, _erlang_bytecode, _erlang_bytecode_forward, srcs, checks = ERLANG_CHECKS, visibility = visibility, **kwargs)

def _escript_main_headers(module):
    """Returns the escript headers that run main/1 of module."""
    return ["shebang", "comment", "{emu_args, \"-escript main %s\"}" % module]

def erlang_escript_archive(name, visibility = None, **kwargs):
    """Packs srcs, hdrs, beam and app into an escript archive that runs on the resolved OTP runtime. Without headers it runs main/1 of the module named like the target."""
    kwargs = erlang_kwargs(kwargs)
    if kwargs.get("headers") == None:
        kwargs["headers"] = _escript_main_headers(name.split("/")[-1])
    srcs = kwargs.get("srcs", [])
    data = kwargs.pop("data", None)
    _escript_archive(name = name + "_upstream", **dx_binary_upstream_kwargs(kwargs, srcs))
    dx_declare_checked(
        _escript_binary,
        name = name,
        checks = ERLANG_CHECKS,
        upstream = ":" + name + "_upstream",
        apps = [kwargs["app"]] if kwargs.get("app") else [],
        srcs = srcs + kwargs.get("hdrs", []),
        data = data,
        visibility = visibility,
        **dx_binary_forward_kwargs(kwargs),
    )

LOCAL_NODE_ARGS = ["-sname", "undefined", "-start_epmd", "false"]

def ct_run_args(extra_args):
    """Returns ct_run arguments that keep a suite off the shared epmd unless it names its node."""
    if type(extra_args) != "list":
        return LOCAL_NODE_ARGS + extra_args
    words = " ".join(extra_args).split(" ")
    if "-sname" in words or "-name" in words:
        return extra_args
    return LOCAL_NODE_ARGS + extra_args

def test_app_label(app):
    """Returns the label of the test variant of the erlang_app at `app`."""
    label = native.package_relative_label(app)
    return label.same_package_label(label.name + TEST_APP_SUFFIX)

def split_test_sources(srcs):
    """Returns the sources and the headers of a test's srcs."""
    return [src for src in srcs if not src.endswith(".hrl")], [src for src in srcs if src.endswith(".hrl")]

def _test_bytecode(name, srcs, hdrs, app, kwargs):
    """Compiles the test modules into <name>/ against `app`, popping the compile attributes from kwargs."""
    erlc_opts = kwargs.pop("erlc_opts")
    if not srcs:
        return []
    common = {"target_compatible_with": kwargs.get("target_compatible_with"), "tags": kwargs.get("tags"), "testonly": True}
    _erlc_opts(name = name + "_erlc_opts", values = erlc_opts, visibility = ["//visibility:private"], **common)
    _erlang_bytecode(
        name = name,
        srcs = srcs,
        hdrs = native.glob(["include/**/*.hrl", "src/**/*.hrl"], exclude = [hdr for hdr in hdrs if not is_label(hdr)], allow_empty = True) + hdrs,
        erlc_opts = ":" + name + "_erlc_opts",
        dest = name,
        deps = [app] + (kwargs.get("deps") or []),
        **common,
    )
    return [":" + name]

def _test(upstream_rule, name, srcs, app, visibility, kwargs, data = []):
    kwargs = erlang_erlc_kwargs(kwargs, DEFAULT_TEST_ERLC_OPTS, test = True)
    app = test_app_label(app)
    deps = (kwargs.get("deps") or []) + (kwargs.pop("runtime_deps", None) or [])
    dx_require_plain_list("erlang test", name, "srcs", srcs)
    erl, hdrs = split_test_sources(srcs)
    upstream = dx_test_upstream_kwargs(kwargs)
    compiled = _test_bytecode(name + "_modules", erl, hdrs, app, upstream)
    upstream_rule(
        name = name + "_upstream",
        app = app,
        compiled_suites = compiled,
        **(upstream | {"data": data + (upstream.get("data") or []), "deps": deps}),
    )
    dx_declare_checked(
        _erlang_forward_test,
        name = name,
        checks = ERLANG_CHECKS,
        testonly = True,
        upstream = ":" + name + "_upstream",
        srcs = srcs,
        apps = [app] + deps,
        visibility = visibility,
        **dx_test_forward_kwargs(kwargs),
    )

def erlang_test(name, *, app, srcs = [], visibility = None, **kwargs):
    """Runs EUnit on the modules of app, which names an erlang_app itself, and on the test modules in srcs."""
    _test(_eunit_test, name, srcs, app, visibility, kwargs)

def erlang_ct_test(name, *, srcs, app, visibility = None, **kwargs):
    """Runs the one *_SUITE.erl in srcs with Common Test against app, which names an erlang_app itself. The other srcs are compiled with it."""
    dx_require_plain_list("erlang_ct_test", name, "srcs", srcs)
    suites = [_module_name(src) for src in srcs if src.endswith("_SUITE.erl")]
    data = native.glob(["test/" + suite + "_data/**/*" for suite in suites], allow_empty = True)
    _test(_ct_test, name, srcs, app, visibility, kwargs | {"ct_run_extra_args": ct_run_args(kwargs.get("ct_run_extra_args", []))}, data)

_erlang_benchmark_lib = dx_private_dep_rule(
    Label("//erlang/private/bench:dx_bench"),
    [_ErlangAppInfo, BeamInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OutputGroupInfo],
    "Provides the dx_bench app erlang_bench loads.",
)

def erlang_bench(name, *, srcs, app, tags = None, runtime_deps = None, **kwargs):
    """erlang_ct_test run by dx bench: dx_bench:run in the suite runs erlperf and writes dx-bench.json."""
    dx_lib_bench_test(name, _erlang_benchmark_lib, erlang_ct_test, dict(kwargs, srcs = srcs, app = app, runtime_deps = runtime_deps), tags = tags, deps_attr = "runtime_deps")
