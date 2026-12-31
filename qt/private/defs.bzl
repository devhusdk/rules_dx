"""Qt C++ and QML rules over rules_cc and the pinned Qt code generators."""

load("@rules_cc//cc:defs.bzl", _cc_binary = "cc_binary", _cc_library = "cc_library", _cc_test = "cc_test")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:defs.bzl", "CC_COVERAGE_TRANSITION", "CcCoverageProbeInfo", "cc_collects_coverage", "cc_coverage_mismatch")
load("//core:cc_driver.bzl", "CL_PATH_MAP_FEATURE")
load("//core:coverage_tools.bzl", "coverage_tool_attrs", "coverage_tools_initializer")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage", "dx_optional_cc_toolchain")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_key.bzl", "on_os", "on_windows")
load("//core:resources.bzl", "dx_without_resource_tags")
load("//core:wrapper.bzl", "dx_declare_library", "dx_forward_data_attr", "dx_forwarded_runtime_providers", "dx_lcov_merger_attr", "dx_quality_sources", "dx_run_env_attrs", "dx_run_environment", "dx_split_output_kwargs", "dx_symlink_default_info", "dx_test_resources_attr", "dx_test_resources_execution_info", "dx_upstream", "dx_upstream_tags", "dx_without_platform_kwargs", "dx_wrap_binary", "dx_wrap_forward_kwargs", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//tools/docs/cc:aspect.bzl", "CC_DOCS_ATTRS", "cc_library_docs")
load(":bundle.bzl", "qt_plugins_rejection")
load(":cells.bzl", "QT_COMPATIBLE_WITH")
load(":checks.bzl", "QT_CHECKS", "QT_SOURCE_SPECS", "qt_library_checks")
load(":constants.bzl", "QT_CC_HDRS", "QT_CC_SRCS", "QT_GENERATED", "QT_QML_SRCS", "QT_REPOSITORY")
load(":generate.bzl", _qt_generate = "qt_generate")
load(":platform.bzl", "QT_PLATFORMS_ATTR", "QT_PLATFORM_TRANSITION", "qt_platform_labels")
load(":providers.bzl", "QtInfo")
load(":rust_bridge.bzl", _qt_rust_bridge = "qt_rust_bridge", _qt_rust_crate = "qt_rust_crate", _qt_rust_runtime_files = "qt_rust_runtime_files")
load(":text.bzl", "qt_framework_path")

visibility("public")

_QT_TIDY_PROFILE = Label("//qt/private:clang_tidy_profile")
_QT_TIDY_PROFILE_TEST = Label("//qt/private:clang_tidy_profile_test")

QT_BUNDLE_RUNPATH = "-Wl,--disable-new-dtags,-rpath,$$ORIGIN/resources/lib"
QT_BUNDLE_MACOS_RUNPATH = "-Wl,-rpath,@executable_path/resources/lib"

_QML_MODULES = ["qml", "quick", "quick_test"]

def _quality_files(ctx):
    return ctx.files.srcs + ctx.files.hdrs + ctx.files.moc_hdrs + ctx.files.textual_hdrs + ctx.files.additional_compiler_inputs + ctx.files.qml_srcs

def _qt_library_forward_impl(ctx):
    upstream = ctx.attr.upstream
    generated = ctx.attr.generated
    return [
        upstream[CcInfo],
        DefaultInfo(
            files = depset(transitive = [upstream[DefaultInfo].files, generated[DefaultInfo].files]),
            runfiles = upstream[DefaultInfo].default_runfiles,
        ),
        generated[QtInfo],
    ] + dx_forwarded_runtime_providers(upstream, "qt_*") + [
        dx_quality_sources(_quality_files(ctx), QT_SOURCE_SPECS, str(ctx.label)),
    ]

_SOURCE_ATTRS = {
    "additional_compiler_inputs": attr.label_list(allow_files = True, doc = "Owned files the compile actions read."),
    "deps": attr.label_list(doc = "Dependencies the QML import context walks."),
    "hdrs": attr.label_list(allow_files = QT_CC_HDRS, doc = "Owned headers."),
    "moc_hdrs": attr.label_list(allow_files = QT_CC_HDRS, doc = "Owned headers moc reads."),
    "qml_srcs": attr.label_list(allow_files = QT_QML_SRCS, doc = "Owned QML sources."),
    "srcs": attr.label_list(allow_files = QT_CC_SRCS + QT_CC_HDRS, doc = "Owned C++ sources."),
    "textual_hdrs": attr.label_list(allow_files = True, doc = "Owned files that other sources include as text."),
}

_qt_library_forward = rule(
    implementation = _qt_library_forward_impl,
    doc = "Forwards a Qt library and owns only its hand-written sources.",
    provides = [CcInfo, DefaultInfo, InstrumentedFilesInfo, QtInfo, QualitySourcesInfo],
    attrs = dict(_SOURCE_ATTRS | CC_DOCS_ATTRS, **{
        "generated": attr.label(mandatory = True, providers = [QtInfo], doc = "Qt code generation target."),
        "upstream": attr.label(mandatory = True, providers = [CcInfo], doc = "Private rules_cc library."),
    }),
)

_FRAMEWORK = ".framework/Versions/A/"

def qt_library_stem(basename):
    """Returns the library name without lib prefix and shared-library suffix, or None."""
    name = basename[3:] if basename.startswith("lib") else basename
    for suffix in [".dylib", ".dll", ".so"]:
        if name.endswith(suffix):
            return name[:-len(suffix)]
    head, sep, version = name.rpartition(".so.")
    if sep and version.isdigit():
        return head
    return name if "." not in name else None

def _links_gui(upstream):
    for f in upstream[DefaultInfo].default_runfiles.files.to_list():
        stem = qt_library_stem(f.basename)
        if stem == "Qt6Gui" and f.basename.endswith(".dll"):
            return True
        if stem == "Qt6Gui" and f.basename.endswith(".so.6") and "_solib_" in f.short_path:
            return True
        if stem == "QtGui" and _FRAMEWORK in f.short_path:
            return True
    return False

def _directory(files, stem):
    for f in files:
        if f.basename == stem or qt_library_stem(f.basename) == stem:
            return f.short_path.rpartition("/")[0]
    fail("no " + stem + " in " + str([f.short_path for f in files]))

def _plugin_path(files):
    roots = {}
    for f in files:
        head, sep, tail = f.short_path.rpartition("/plugins/")
        if sep and "/" in tail:
            roots[head + "/plugins"] = True
    if len(roots) != 1:
        fail("qt plugins must share one plugins directory, got " + str(sorted(roots.keys())))
    return roots.keys()[0]

def _run_environment(ctx, gui):
    environment = {"QT_ASSUME_STDERR_HAS_CONSOLE": "1"}
    if len(ctx.files.plugins) > 0:
        environment["QT_PLUGIN_PATH"] = _plugin_path(ctx.files.plugins)
    inherited = []
    if gui:
        if len([f for f in ctx.files.fonts if f.basename == "fonts.conf"]) > 0:
            environment["FONTCONFIG_PATH"] = _directory(ctx.files.fonts, "fonts.conf")
        elif len([f for f in ctx.files.fonts if f.extension == "ttf"]) > 0:
            environment["QT_QPA_FONTDIR"] = _directory(ctx.files.fonts, "DejaVuSans.ttf")
        environment["QT_QPA_PLATFORM_PLUGIN_PATH"] = _directory(ctx.files.platform_plugins, "qoffscreen")
        if ctx.attr._headless:
            environment["QT_QPA_PLATFORM"] = "offscreen"
            environment["QT_QUICK_BACKEND"] = "software"
            environment["QT_FORCE_STDERR_LOGGING"] = "1"
    upstream = dx_upstream(ctx)
    if RunEnvironmentInfo in upstream:
        environment.update(upstream[RunEnvironmentInfo].environment)
        inherited = upstream[RunEnvironmentInfo].inherited_environment
    roots = [f for f in ctx.files.qml_imports if f.basename == "builtins.qmltypes"]
    if len(ctx.files.qml_imports) > 0 and len(roots) != 1:
        fail(str(ctx.label) + ": qml_imports holds no single builtins.qmltypes at the import root")
    if len(roots) == 1:
        environment["QML_IMPORT_PATH"] = roots[0].short_path.rpartition("/")[0]
    return RunEnvironmentInfo(environment = environment, inherited_environment = inherited)

def _runtime_links(upstream, runtime):
    """Returns runfiles links putting the DLLs a Windows executable loads at run time in its working directory, one per name."""
    if not runtime:
        return {}
    links = {}
    for f in upstream[DefaultInfo].default_runfiles.files.to_list() + runtime:
        if f.basename.endswith(".dll"):
            links.setdefault(f.basename, f)
    return links

def _qt_executable_forward_impl(ctx):
    upstream = dx_upstream(ctx)
    gui = _links_gui(upstream)
    extra = ctx.files.qml_runtime + ctx.files.qml_imports + ctx.files.plugins + (ctx.files.fonts + ctx.files.platform_plugins if gui else [])
    run_environment = _run_environment(ctx, gui)
    runfiles = ctx.runfiles(files = extra, symlinks = _runtime_links(upstream, ctx.files.qml_runtime))
    toolchain = dx_optional_cc_toolchain(ctx) if ctx.configuration.coverage_enabled and hasattr(ctx.attr, "collect_native") else None
    if toolchain and cc_collects_coverage(toolchain.compiler):
        mismatch = cc_coverage_mismatch(toolchain.compiler, ctx.attr._coverage_probe[0][CcCoverageProbeInfo].llvm, "qt_cc_test")
        if mismatch:
            fail(mismatch)
        coverage = dx_native_test_coverage(ctx, upstream)
        environment = dict(run_environment.environment)
        environment.update(coverage.env.environment)
        return [
            dx_symlink_default_info(ctx, "qt_*", runfiles),
            coverage.instrumented,
            dx_run_environment(ctx, RunEnvironmentInfo(environment = environment, inherited_environment = coverage.env.inherited_environment)),
            dx_quality_sources(_quality_files(ctx), QT_SOURCE_SPECS, str(ctx.label)),
        ] + ([upstream[OutputGroupInfo]] if OutputGroupInfo in upstream else [])
    out = [
        dx_symlink_default_info(ctx, "qt_*", runfiles),
        dx_run_environment(ctx, run_environment),
        dx_quality_sources(_quality_files(ctx), QT_SOURCE_SPECS, str(ctx.label)),
    ]
    if InstrumentedFilesInfo in upstream:
        out.append(upstream[InstrumentedFilesInfo])
    if OutputGroupInfo in upstream:
        out.append(upstream[OutputGroupInfo])
    if CcInfo in upstream:
        out.append(upstream[CcInfo])
    return out

def _qt_test_forward_impl(ctx):
    """Forwards the Qt test and reserves test_resources for the test action."""
    return _qt_executable_forward_impl(ctx) + dx_test_resources_execution_info(ctx)

_EXECUTABLE_ATTRS = dict(_SOURCE_ATTRS, **{
    "fonts": attr.label(allow_files = True, doc = "Pinned fontconfig configuration and fonts for Qt Gui."),
    "platform_plugins": attr.label(allow_files = True, doc = "Qt platform plugins for Qt Gui."),
    "plugins": attr.label_list(allow_files = True, doc = "Qt runtime plugin files put on QT_PLUGIN_PATH."),
    "qml_imports": attr.label(allow_files = True, doc = "Qt QML import tree put on QML_IMPORT_PATH."),
    "qml_runtime": attr.label(allow_files = True, doc = "Qt QML module libraries that Windows loads from the working directory."),
    "upstream": attr.label(mandatory = True, providers = [CcInfo], doc = "Private rules_cc executable."),
})

_qt_binary_forward = rule(
    implementation = _qt_executable_forward_impl,
    doc = "Forwards a Qt executable and owns only its hand-written sources.",
    executable = True,
    cfg = QT_PLATFORM_TRANSITION,
    provides = [DefaultInfo, QualitySourcesInfo, RunEnvironmentInfo],
    attrs = dict(_EXECUTABLE_ATTRS, _headless = attr.bool(default = False), **(QT_PLATFORMS_ATTR | dx_forward_data_attr() | dx_run_env_attrs())),
)

_qt_forward_test = rule(
    implementation = _qt_test_forward_impl,
    doc = "Forwards a Qt test and owns only its hand-written sources.",
    test = True,
    initializer = coverage_tools_initializer(dx_native_coverage_tools()),
    cfg = QT_PLATFORM_TRANSITION,
    provides = [DefaultInfo, QualitySourcesInfo, RunEnvironmentInfo],
    attrs = dict(_EXECUTABLE_ATTRS, _headless = attr.bool(default = True), upstream = attr.label(mandatory = True, providers = [CcInfo], cfg = CC_COVERAGE_TRANSITION, doc = "Private rules_cc test."), _coverage_probe = attr.label(default = Label("//cc/private:coverage_probe"), cfg = CC_COVERAGE_TRANSITION), **(QT_PLATFORMS_ATTR | dx_lcov_merger_attr() | dx_native_coverage_attrs() | coverage_tool_attrs(dx_native_coverage_tools()) | dx_forward_data_attr() | dx_run_env_attrs() | dx_test_resources_attr())),
    exec_groups = {"test": exec_group()},
    toolchains = dx_native_coverage_toolchains(),
)

def _qt_frameworks_impl(ctx):
    staged = {}
    for dep in ctx.attr.deps:
        for linker_input in dep[CcInfo].linking_context.linker_inputs.to_list():
            for f in linker_input.additional_inputs:
                relative = qt_framework_path(f.short_path)
                if relative != None and relative not in staged:
                    staged[relative] = f
    if len(staged) == 0:
        return [CcInfo(), DefaultInfo()]
    outputs = []
    for relative in sorted(staged.keys()):
        out = ctx.actions.declare_file(ctx.label.name + "/" + relative)
        ctx.actions.symlink(output = out, target_file = staged[relative])
        outputs.append(out)
    linking_context = cc_common.create_linking_context(linker_inputs = depset([cc_common.create_linker_input(
        owner = ctx.label,
        user_link_flags = ["-Wl,-rpath,@loader_path/" + ctx.label.name],
    )]))
    return [
        CcInfo(linking_context = linking_context),
        DefaultInfo(files = depset(outputs), runfiles = ctx.runfiles(files = outputs)),
    ]

qt_frameworks = rule(
    implementation = _qt_frameworks_impl,
    doc = "Stages the Qt frameworks a binary in the same package links and adds their rpath.",
    provides = [CcInfo],
    attrs = {
        "deps": attr.label_list(providers = [CcInfo], doc = "Qt libraries the binary links."),
    },
)

def _bundle_runpath():
    return on_os([QT_BUNDLE_RUNPATH], macos = [QT_BUNDLE_MACOS_RUNPATH], windows = [])

def _no_object_linkopts():
    return on_windows(["/IGNORE:4001"], [])

def _pic_copts():
    return on_windows([], ["-fPIC"])

def _include_copts(name):
    repository = native.repository_name().lstrip("@")
    package = native.package_name()
    parts = (["external", repository] if repository != "" else []) + ([package] if package != "" else [])
    directory = "/".join(parts) if len(parts) > 0 else "."
    return _pic_copts() + ["-I" + directory, "-I$(BINDIR)/" + directory, "-I$(BINDIR)/" + directory + "/" + QT_GENERATED + "/" + name]

def _generate(name, qt, deps, srcs, hdrs, moc_hdrs, moc_srcs, forms, copts, defines, includes, resources, resource_prefix, translations, qml_srcs, uri, qml_depends, version, tags, testonly, target_compatible_with):
    uses_qml = uri != None
    _qt_generate(
        name = name + "_qt",
        base = name,
        deps = deps,
        hdrs = hdrs,
        copts = copts,
        defines = defines,
        forms = forms,
        includes = includes,
        lrelease = qt + "//:lrelease" if translations else None,
        metatypes = [qt + "//:metatypes"] if uses_qml else [],
        moc = qt + "//:moc",
        moc_hdrs = moc_hdrs,
        moc_srcs = moc_srcs,
        qml_depends = qml_depends,
        qml_srcs = qml_srcs,
        qmltyperegistrar = qt + "//:qmltyperegistrar" if uses_qml else None,
        rcc = qt + "//:rcc",
        resource_prefix = resource_prefix,
        resources = resources,
        srcs = srcs,
        translations = translations,
        uic = qt + "//:uic",
        uri = uri if uses_qml else "",
        version = version,
        tags = dx_upstream_tags(tags),
        testonly = testonly,
        target_compatible_with = target_compatible_with,
        visibility = ["//visibility:private"],
    )
    native.filegroup(
        name = name + "_qt_srcs",
        srcs = [":" + name + "_qt"],
        output_group = "qt_srcs",
        tags = dx_upstream_tags(tags),
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    native.filegroup(
        name = name + "_qt_hdrs",
        srcs = [":" + name + "_qt"],
        output_group = "qt_hdrs",
        tags = dx_upstream_tags(tags),
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    native.filegroup(
        name = name + "_qt_mocs",
        srcs = [":" + name + "_qt"],
        output_group = "qt_mocs",
        tags = dx_upstream_tags(tags),
        testonly = testonly,
        visibility = ["//visibility:private"],
    )

def _compiler_inputs(name, kwargs):
    return (kwargs.get("additional_compiler_inputs") or []) + [":" + name + "_qt_mocs"]

def _qt_deps(qt, deps, modules, forms):
    wanted = modules + ["widgets"] if forms and "widgets" not in modules else modules
    return deps + [qt + "//:" + module for module in wanted]

def _tidy_profile(kwargs, test):
    profile = _QT_TIDY_PROFILE_TEST if test else _QT_TIDY_PROFILE
    kwargs["aspect_hints"] = kwargs.get("aspect_hints", []) + [profile]

def _gate(kwargs):
    kwargs["target_compatible_with"] = kwargs.get("target_compatible_with", []) + QT_COMPATIBLE_WITH

def _compile_features(kwargs):
    kwargs["features"] = kwargs.get("features", []) + ["external_include_paths", CL_PATH_MAP_FEATURE]

def _library(name, srcs, hdrs, moc_hdrs, moc_srcs, forms, resources, resource_prefix, translations, deps, modules, qt, qml_srcs, uri, qml_depends, version, copts, visibility, kwargs, owned = True):
    outputs = {"docs": cc_library_docs} if owned else {}
    options, kwargs = dx_split_output_kwargs(outputs, kwargs)
    _gate(kwargs)
    _compile_features(kwargs)
    _tidy_profile(kwargs, "test" in modules)
    effective_deps = _qt_deps(qt, deps, modules, forms)
    tags = kwargs.pop("tags", None)
    testonly = kwargs.get("testonly", None)
    compatible = kwargs.get("target_compatible_with", None)
    upstream_linkopts = kwargs.pop("linkopts", [])
    _generate(name, qt, effective_deps, srcs, hdrs, moc_hdrs, moc_srcs, forms, copts + _include_copts(name), kwargs.get("defines", []) + kwargs.get("local_defines", []), kwargs.get("includes", []), resources, resource_prefix, translations, qml_srcs, uri, qml_depends, version, tags, testonly, compatible)
    _cc_library(
        name = name + "_upstream",
        srcs = srcs + [":" + name + "_qt_srcs"],
        hdrs = hdrs + moc_hdrs + [":" + name + "_qt_hdrs"],
        copts = copts + _include_copts(name),
        deps = effective_deps,
        alwayslink = True,
        linkstatic = True,
        linkopts = upstream_linkopts,
        tags = dx_upstream_tags(tags),
        visibility = ["//visibility:private"],
        **dx_without_platform_kwargs(kwargs | {"additional_compiler_inputs": _compiler_inputs(name, kwargs)}),
    )
    dx_declare_library(
        _qt_library_forward,
        name = name,
        checks = qt_library_checks(qml_srcs),
        outputs = outputs,
        srcs = srcs if owned else [],
        hdrs = hdrs if owned else [],
        moc_hdrs = moc_hdrs if owned else [],
        textual_hdrs = kwargs.get("textual_hdrs") if owned else [],
        additional_compiler_inputs = kwargs.get("additional_compiler_inputs") if owned else [],
        qml_srcs = qml_srcs,
        deps = deps,
        generated = ":" + name + "_qt",
        upstream = ":" + name + "_upstream",
        visibility = visibility,
        **(dx_wrap_forward_kwargs(dict(kwargs, tags = tags)) | options),
    )

def qt_cc_library(
        name,
        srcs = None,
        hdrs = [],
        moc_hdrs = [],
        moc_srcs = [],
        forms = [],
        resources = [],
        resource_prefix = "/",
        translations = [],
        deps = None,
        modules = ["core"],
        qt = None,
        copts = [],
        visibility = None,
        **kwargs):
    """Declares a C++ library whose moc, uic and rcc outputs are generated from declared inputs. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    qt = qt or QT_REPOSITORY
    srcs = srcs or []
    deps = deps or []
    _library(name, srcs, hdrs, moc_hdrs, moc_srcs, forms, resources, resource_prefix, translations, deps, modules, qt, [], None, [], "1.0", copts, visibility, kwargs)

def qt_qml_module(
        name,
        uri,
        version = "1.0",
        qml_srcs = [],
        qml_depends = [],
        srcs = None,
        hdrs = [],
        moc_hdrs = [],
        moc_srcs = [],
        resources = [],
        resource_prefix = "/",
        translations = [],
        deps = None,
        modules = ["qml"],
        qt = None,
        copts = [],
        visibility = None,
        **kwargs):
    """Declares a QML module with its qmldir, qmltypes, resources and C++ types. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    qt = qt or QT_REPOSITORY
    srcs = srcs or []
    deps = deps or []
    _library(name, srcs, hdrs, moc_hdrs, moc_srcs, [], resources, resource_prefix, translations, deps, modules, qt, qml_srcs, uri, qml_depends, version, copts, visibility, kwargs)

def _uses_qml(modules):
    return len([module for module in modules if module in _QML_MODULES]) > 0

def _qml_plugin_deps(qt, modules):
    """Returns the library that Windows finds for the QtQml import plugin only next to the executable."""
    return on_windows([qt + "//:qml_meta"], []) if _uses_qml(modules) else []

_GUI_MODULES = ["gui", "quick", "widgets"]

_WINDOWS_TEST_CONSOLE = Label("//qt/private:windows_test_console")

def _windows_console(test, modules):
    if not test or len([module for module in modules if module in _GUI_MODULES]) == 0:
        return []
    return on_windows([_WINDOWS_TEST_CONSOLE], [])

def _count_tests(test, qt, modules):
    """Returns the library that fails a Qt Test program without a test function. The `quick_test` module does the same itself, so a test that gets Qt Quick Test through a dependency is covered too."""
    return [qt + "//:count_tests"] if test and "test" in modules else []

def _executable(rule_kind, name, srcs, hdrs, moc_hdrs, moc_srcs, forms, resources, resource_prefix, translations, deps, modules, qt, plugins, copts, visibility, kwargs):
    _gate(kwargs)
    _tidy_profile(kwargs, rule_kind == "test" or "test" in modules)
    platforms = qt_platform_labels(kwargs.pop("platforms", []))
    rejection = qt_plugins_rejection("qt_cc_" + rule_kind, name, plugins)
    if rejection != None:
        fail(rejection)
    effective_deps = _qt_deps(qt, deps, modules, forms)
    test = rule_kind == "test"
    tags = kwargs.get("tags", None)
    if test:
        tags = dx_without_resource_tags(tags)
    _generate(name, qt, effective_deps, srcs, hdrs, moc_hdrs, moc_srcs, forms, copts + _include_copts(name), kwargs.get("defines", []) + kwargs.get("local_defines", []), kwargs.get("includes", []), resources, resource_prefix, translations, [], None, [], "1.0", tags, True if test else kwargs.get("testonly", None), kwargs.get("target_compatible_with", None))
    upstream_kwargs = dict(kwargs)
    _compile_features(upstream_kwargs)
    upstream_kwargs.setdefault("linkstatic", on_windows(True, False))
    upstream_kwargs["linkopts"] = upstream_kwargs.get("linkopts", []) + _no_object_linkopts()
    if not test:
        upstream_kwargs["linkopts"] = upstream_kwargs["linkopts"] + _bundle_runpath()
    qt_frameworks(
        name = name + "_qt_frameworks",
        deps = effective_deps,
        tags = dx_upstream_tags(tags),
        testonly = True if test else kwargs.get("testonly", None),
        target_compatible_with = kwargs.get("target_compatible_with", None),
        visibility = ["//visibility:private"],
    )
    upstream_kwargs["copts"] = copts + _include_copts(name)
    upstream_kwargs["additional_compiler_inputs"] = _compiler_inputs(name, kwargs)
    upstream_kwargs["deps"] = effective_deps + [":" + name + "_qt_frameworks"] + _qml_plugin_deps(qt, modules) + _windows_console(test or kwargs.get("testonly", False), modules) + _count_tests(test, qt, modules)
    wrap = dx_wrap_test if test else dx_wrap_binary
    wrap(
        name,
        _cc_test if test else _cc_binary,
        _qt_forward_test if test else _qt_binary_forward,
        srcs + hdrs + moc_hdrs + [":" + name + "_qt_srcs", ":" + name + "_qt_hdrs"],
        visibility = visibility,
        upstream_kwargs = upstream_kwargs,
        extra_forward_kwargs = {
            "hdrs": hdrs,
            "moc_hdrs": moc_hdrs,
            "additional_compiler_inputs": kwargs.get("additional_compiler_inputs"),
            "deps": deps,
            "fonts": qt + "//:fonts",
            "platform_plugins": qt + "//:platforms",
            "plugins": [qt + "//:plugins_" + plugin for plugin in plugins],
            "qml_imports": qt + "//:qml_imports" if _uses_qml(modules) else None,
            "qml_runtime": qt + "//:qml_runtime" if _uses_qml(modules) else None,
            "platforms": platforms,
        },
        quality_srcs = srcs,
        checks = QT_CHECKS,
        **kwargs,
    )

def qt_cc_binary(
        name,
        *,
        srcs = None,
        hdrs = [],
        moc_hdrs = [],
        moc_srcs = [],
        forms = [],
        resources = [],
        resource_prefix = "/",
        translations = [],
        deps = None,
        modules = ["core"],
        qt = None,
        plugins = [],
        copts = [],
        visibility = None,
        **kwargs):
    """Declares a Qt executable over cc_binary. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    qt = qt or QT_REPOSITORY
    srcs = srcs or []
    deps = deps or []
    _executable("binary", name, srcs, hdrs, moc_hdrs, moc_srcs, forms, resources, resource_prefix, translations, deps, modules, qt, plugins, copts, visibility, kwargs)

def qt_cc_test(
        name,
        *,
        srcs = None,
        hdrs = [],
        moc_hdrs = [],
        moc_srcs = [],
        forms = [],
        resources = [],
        resource_prefix = "/",
        translations = [],
        deps = None,
        modules = ["core", "test"],
        qt = None,
        plugins = [],
        copts = [],
        visibility = None,
        **kwargs):
    """Declares a QtTest executable over cc_test. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    qt = qt or QT_REPOSITORY
    srcs = srcs or []
    deps = deps or []
    _executable("test", name, srcs, hdrs, moc_hdrs, moc_srcs, forms, resources, resource_prefix, translations, deps, modules, qt, plugins, copts, visibility, kwargs)

def _output_group(name, target, group, testonly = None):
    native.filegroup(
        name = name,
        srcs = [target],
        output_group = group,
        tags = ["manual"],
        testonly = testonly,
        visibility = ["//visibility:private"],
    )

def qt_rust_runtime(name, core, **kwargs):
    """Declares the CXX-Qt runtime library over one QtCore target."""
    _qt_rust_runtime_files(
        name = name + "_files",
        tags = ["manual"],
        visibility = ["//visibility:private"],
    )
    _output_group(name + "_hdrs", ":" + name + "_files", "qt_rust_hdrs")
    _output_group(name + "_srcs", ":" + name + "_files", "qt_rust_srcs")
    _compile_features(kwargs)
    _cc_library(
        name = name,
        srcs = [":" + name + "_srcs"],
        hdrs = [":" + name + "_hdrs"],
        copts = _pic_copts(),
        includes = [name + "_files"],
        deps = [core],
        alwayslink = True,
        linkstatic = True,
        linkopts = kwargs.pop("linkopts", []),
        **kwargs,
    )

def qt_rust_cc_library(
        name,
        bridges,
        rust,
        cc_deps = [],
        generator = None,
        uri = None,
        version = "1.0",
        qml_srcs = [],
        qml_depends = [],
        modules = None,
        qt = None,
        copts = [],
        visibility = None,
        **kwargs):
    """Declares the Qt C++ library generated from CXX-Qt bridges of one Rust crate. `qt` is the Qt SDK repository, such as `"@my_qt"`. `None` uses the Qt SDK rules_dx pins."""
    qt = qt or QT_REPOSITORY
    _gate(kwargs)
    testonly = kwargs.get("testonly", None)
    shared = dx_pick_kwargs(kwargs, ("deprecation", "testonly", "target_compatible_with"))
    _qt_rust_bridge(
        name = name + "_bridge",
        bridges = bridges,
        generator = generator,
        tags = (kwargs.get("tags", None) or []) + ["manual"],
        visibility = visibility,
        **shared,
    )
    _qt_rust_crate(
        name = name + "_crate",
        crate = rust,
        tags = kwargs.get("tags", None),
        visibility = visibility,
        **shared,
    )
    _output_group(name + "_bridge_hdrs", ":" + name + "_bridge", "qt_rust_hdrs", testonly)
    _output_group(name + "_bridge_moc", ":" + name + "_bridge", "qt_rust_moc_hdrs", testonly)
    _output_group(name + "_bridge_srcs", ":" + name + "_bridge", "qt_rust_srcs", testonly)
    _library(
        name,
        [":" + name + "_bridge_srcs"],
        [":" + name + "_bridge_hdrs"],
        [":" + name + "_bridge_moc"],
        [],
        [],
        [],
        "/",
        [],
        cc_deps + [":" + name + "_crate", qt + "//:cxx_qt"],
        modules if modules != None else (["qml"] if uri != None else ["core"]),
        qt,
        qml_srcs,
        uri,
        qml_depends,
        version,
        copts,
        visibility,
        kwargs,
        owned = False,
    )
