"""Thin Flutter wrappers over rules_flutter."""

load("@rules_apple//apple:providers.bzl", "AppleBundleInfo")
load("@rules_dart//dart:providers.bzl", "DartAnalyzableInfo", "DartInfo", "DartUsedWithoutImportInfo")
load("@rules_flutter//flutter:android.bzl", _flutter_android_app = "flutter_android_app", _flutter_android_build = "flutter_android_build")
load("@rules_flutter//flutter:defs.bzl", _flutter_application = "flutter_application", _flutter_font = "flutter_font", _flutter_font_family = "flutter_font_family", _flutter_gen_l10n = "flutter_gen_l10n", _flutter_library = "flutter_library", _flutter_test = "flutter_test")
load("@rules_flutter//flutter:ios.bzl", _flutter_ios_app = "flutter_ios_app")
load("@rules_flutter//flutter:providers.bzl", "FlutterApplicationInfo", "FlutterApplicationInputsInfo", "FlutterInfo")
load("@rules_flutter//flutter:web.bzl", _flutter_web_app = "flutter_web_app", _flutter_web_bundle = "flutter_web_bundle")
load("//android/private/packaging:package_check.bzl", "abis_for_platforms", "apk_file", "package_check_test", "single_apk")
load("//android/private/packaging:run.bzl", "ANDROID_RUN_ATTRS", "android_run_info")
load("//apple/private/ios:cell.bzl", "APPLE_BUILD_HOST", "simulator_app_providers", "simulator_app_rule")
load("//apple/private/ios:defs.bzl", "ios_app_transition")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform.bzl", "PLATFORMS_ATTRS", "PLATFORM_LABELS", "platform_labels")
load("//core:platform_support.bzl", "compatible_with")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_platform_kwargs", "dx_private_dep_rule", "dx_without_platform_kwargs", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//dart/private/quality:checks.bzl", "DART_SOURCE_SPECS")
load("//flutter/private:checks.bzl", "FLUTTER_CHECKS")
load("//flutter/private:platforms.bzl", FLUTTER_SUPPORT = "PLATFORM_SUPPORT")
load("//tools/docs/dart:aspect.bzl", "DART_DOCS_ATTRS", "dart_library_docs")

visibility(["//flutter", "//flutter/tests", "//flutter/tests/conformance", "//flutter/tests/fixtures/bench", "//flutter/tests/fixtures/flutter_app/app", "//flutter/tests/fixtures/flutter_app/web"])

flutter_gen_l10n = _flutter_gen_l10n

flutter_font = _flutter_font

flutter_font_family = _flutter_font_family

FLUTTER_SOURCE_EXTS = [".dart"]

FLUTTER_COMPATIBLE_WITH = compatible_with(FLUTTER_SUPPORT)

_ANDROID_PLATFORMS = ["android_arm64", "android_x86_64"]

_FLUTTER = dx_language_spec(what = "flutter_*", quality_specs = DART_SOURCE_SPECS, allow_files = FLUTTER_SOURCE_EXTS)

_flutter_library_forward = dx_library_forward_rule(
    _FLUTTER,
    dx_forward_spec(
        provides = [DartInfo, DefaultInfo, FlutterInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DartInfo, "DartInfo"), (FlutterInfo, "FlutterInfo")],
        upstream_providers = [[DartInfo, FlutterInfo]],
        quiet_providers = [DartAnalyzableInfo, DartUsedWithoutImportInfo],
        extra_attrs = DART_DOCS_ATTRS,
        runtime = "besteffort",
    ),
)

_flutter_forward_test = dx_executable_forward_rule(
    _FLUTTER,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [DartAnalyzableInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo")],
        upstream_providers = [[DartAnalyzableInfo]],
        extra_attrs = dx_lcov_merger_attr(),
    ),
)

_flutter_web_forward = dx_library_forward_rule(
    _FLUTTER,
    dx_forward_spec(
        provides = [DartAnalyzableInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo")],
        upstream_providers = [[DartAnalyzableInfo]],
        runtime = "besteffort",
    ),
)

_flutter_app_forward = dx_library_forward_rule(
    _FLUTTER,
    dx_forward_spec(
        provides = [DefaultInfo, FlutterApplicationInputsInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(FlutterApplicationInputsInfo, "FlutterApplicationInputsInfo")],
        upstream_providers = [[FlutterApplicationInputsInfo]],
        quiet_providers = [DartAnalyzableInfo, FlutterApplicationInfo],
        runtime = "besteffort",
    ),
)

def _invalid_impl(ctx):
    fail(ctx.attr.message)

_invalid = rule(
    implementation = _invalid_impl,
    doc = "Fails analysis with the given message.",
    attrs = {"message": attr.string(doc = "Failure message.", mandatory = True)},
)

def _declare_invalid(name, message, kwargs, visibility):
    checked = dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH)
    _invalid(
        name = name,
        message = message,
        tags = checked.get("tags", []),
        testonly = checked.get("testonly"),
        target_compatible_with = checked["target_compatible_with"],
        visibility = visibility,
    )

def flutter_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over flutter_library."""
    dx_wrap(name, _flutter_library, _flutter_library_forward, srcs or [], visibility = visibility, checks = FLUTTER_CHECKS, outputs = {"docs": dart_library_docs}, **dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH))

def flutter_test(name, *, srcs = None, main = None, app = None, visibility = None, **kwargs):
    """Thin wrapper over flutter_test. main is name.dart, then test/name.dart, else the single src."""
    main = dx_infer_main("flutter_test", name, main, srcs, dx_main_candidates(name, ".dart", ["test"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH)
    dx_wrap_test(name, _flutter_test, _flutter_forward_test, srcs, visibility = visibility, checks = FLUTTER_CHECKS, upstream_kwargs = dict(kwargs, main = main, application = app), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

_flutter_benchmark_lib = dx_private_dep_rule(
    Label("//dart/private/bench"),
    [DartAnalyzableInfo, DartInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OutputGroupInfo],
    "Provides the dx_bench package flutter_bench links.",
)

def flutter_bench(name, *, srcs = None, main = None, app = None, deps = None, tags = None, **kwargs):
    """A flutter_test run by dx bench: a testWidgets body awaits runAsyncBenchmarks from package:dx_bench."""
    main = dx_infer_main("flutter_bench", name, main, srcs, dx_main_candidates(name, ".dart", ["test"]))
    dx_lib_bench_test(name, _flutter_benchmark_lib, flutter_test, dict(kwargs, srcs = srcs, main = main, app = app, deps = deps), tags = tags)

def flutter_app(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over flutter_application. main is name.dart, then lib/main.dart, else the single src."""
    main = dx_infer_main("flutter_app", name, main, srcs, dx_main_candidates(name, ".dart") + ["lib/main.dart"])
    kwargs = dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH)
    dx_wrap(
        name,
        _flutter_application,
        _flutter_app_forward,
        srcs,
        visibility = visibility,
        checks = FLUTTER_CHECKS,
        upstream_kwargs = dict(kwargs, main = main),
        quality_srcs = dx_entry_quality_srcs(main, srcs),
        **kwargs,
    )

def flutter_web_app(name, *, app, visibility = None, **kwargs):
    """Thin wrapper over flutter_web_app, the web bundle of a flutter_app."""
    kwargs = dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH)
    dx_wrap_binary(name, _flutter_web_app, _flutter_web_forward, None, visibility = visibility, checks = FLUTTER_CHECKS, upstream_kwargs = dict(kwargs, application = app), extra_forward_kwargs = {"sets_min_os": True}, **kwargs)

def flutter_web_bundle(name, *, app, **kwargs):
    """Thin wrapper over flutter_web_bundle, for dart2js or canvaskit builds."""
    _flutter_web_bundle(name = name, application = app, **dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH))

def _flutter_android_run_impl(ctx):
    return [android_run_info(ctx, ctx.files.packages, apk = single_apk(ctx.attr.packages), app_id = ctx.attr.app_id)]

_flutter_android_run = rule(
    implementation = _flutter_android_run_impl,
    doc = "Builds the packages of one Flutter Android app, which `dx run` installs and opens.",
    attrs = {
        "app_id": attr.string(mandatory = True, doc = "The application id."),
        "packages": attr.label(mandatory = True, doc = "The packages upstream builds."),
    } | ANDROID_RUN_ATTRS,
    executable = True,
)

def flutter_android_app(name, app, app_id, platforms = ["android_arm64"], visibility = None, **kwargs):
    """Thin wrapper over flutter_android_app, one APK that holds the ABI of each of its platforms."""
    android_platforms = platform_labels(platforms)
    known = [PLATFORM_LABELS[platform] for platform in _ANDROID_PLATFORMS]
    if not platforms or [label for label in android_platforms if label not in known]:
        _declare_invalid(name, "flutter_android_app: platforms {} must name one or more of {}".format(platforms, ", ".join(_ANDROID_PLATFORMS)), kwargs, visibility)
        return
    manifest_values = kwargs.get("manifest_values")
    if type(manifest_values) == "dict" and "applicationId" in manifest_values:
        _declare_invalid(name, "flutter_android_app: set applicationId with app_id, not in manifest_values", kwargs, visibility)
        return
    app_kwargs = dx_language_kwargs(kwargs, compatible_with = FLUTTER_COMPATIBLE_WITH)
    tags = app_kwargs.get("tags") or []
    _flutter_android_app(
        name = name + "_apk",
        application = app,
        application_id = app_id,
        visibility = ["//visibility:private"],
        **dict(dx_without_platform_kwargs(app_kwargs), tags = tags + ["manual"]),
    )
    _flutter_android_build(
        name = name + "_packages",
        android_platforms = android_platforms,
        targets = [":" + name + "_apk"],
        tags = tags + ["manual"],
        testonly = app_kwargs.get("testonly"),
        visibility = ["//visibility:private"],
    )
    _flutter_android_run(
        name = name,
        app_id = app_id,
        packages = ":" + name + "_packages",
        tags = tags,
        testonly = app_kwargs.get("testonly"),
        deprecation = app_kwargs.get("deprecation"),
        visibility = visibility,
        **dx_platform_kwargs(app_kwargs),
    )
    apk_file(
        name = name + "_unsigned_file",
        src = ":" + name + "_packages",
        unsigned = True,
        tags = tags,
        testonly = app_kwargs.get("testonly"),
        visibility = visibility,
        **dx_platform_kwargs(app_kwargs),
    )
    package_check_test(
        name = name + "_check_test",
        size = "small",
        abis = abis_for_platforms(platforms),
        packages = [":" + name + "_unsigned_file"],
        tags = tags,
        visibility = visibility,
        **dx_platform_kwargs(app_kwargs),
    )

def _flutter_ios_simulator_app_impl(ctx):
    return simulator_app_providers(ctx, ctx.attr.bundle)

_flutter_ios_simulator_app = simulator_app_rule(
    implementation = _flutter_ios_simulator_app_impl,
    doc = "Builds one Flutter iOS app for the arm64 simulator in debug mode whatever platform and mode flags are set. Without `-c dbg` it holds no debug map and nothing for flutter_bazel, which both name paths of the configuration.",
    cfg = ios_app_transition(
        {"//command_line_option:compilation_mode": "dbg"},
        unless_debug = {
            "//command_line_option:linkopt": ["-Wl,-S"],
            str(Label("@rules_flutter//flutter:dev_tool_support")): False,
        },
    ),
    attrs = {
        "bundle": attr.label(
            doc = "The upstream Flutter iOS application.",
            mandatory = True,
            providers = [AppleBundleInfo],
        ),
    } | {name: PLATFORMS_ATTRS[name] for name in ["platforms", "platforms_move_to"]},
)

def flutter_ios_app(name, app, bundle_id, **kwargs):
    """Thin wrapper over flutter_ios_app."""
    visibility = kwargs.pop("visibility", None)
    if kwargs.get("platforms"):
        _declare_invalid(name, "flutter_ios_app: takes no platforms, it builds for ios_sim_arm64", kwargs, visibility)
        return
    tags = kwargs.get("tags") or []
    testonly = kwargs.get("testonly", False)
    _flutter_ios_app(
        name = name + "_bundle",
        application = app,
        bundle_id = bundle_id,
        visibility = ["//visibility:private"],
        **dx_language_kwargs(dict(dx_without_platform_kwargs(kwargs), tags = tags + ["manual"]), compatible_with = FLUTTER_COMPATIBLE_WITH + APPLE_BUILD_HOST),
    )
    _flutter_ios_simulator_app(
        name = name,
        bundle = ":" + name + "_bundle",
        tags = tags,
        testonly = testonly,
        deprecation = kwargs.get("deprecation"),
        visibility = visibility,
        **dx_platform_kwargs(dict(kwargs, platforms = ["ios_sim_arm64"], target_compatible_with = (kwargs.get("target_compatible_with") or []) + APPLE_BUILD_HOST)),
    )
