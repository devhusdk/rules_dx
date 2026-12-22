"""Analysis tests of the resolved Kotlin toolchain and the actions it runs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "on_os")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

_KT_TOOLCHAIN_TYPE = "@rules_kotlin//kotlin:kt_toolchain_type"

_ReportModeInfo = provider(
    doc = "The resolved Kotlin toolchain's unused-deps reporting mode.",
    fields = {"mode": "The `experimental_report_unused_deps` value."},
)

def _report_mode_impl(ctx):
    return [_ReportModeInfo(mode = ctx.toolchains[_KT_TOOLCHAIN_TYPE].experimental_report_unused_deps)]

_report_mode = rule(
    implementation = _report_mode_impl,
    doc = "Returns the resolved Kotlin toolchain's unused-deps reporting mode.",
    toolchains = [_KT_TOOLCHAIN_TYPE],
)

def _report_off_impl(env, target):
    mode = target[_ReportModeInfo].mode
    asserts.equals(
        env,
        "off",
        mode,
        "Kotlin toolchain reports unused deps as %r; any reporting mode makes JdepsMerge open the kapt stub jar or the -kt.jar without declaring them" % mode,
    )

_report_off_test = target_test(_report_off_impl)

def kotlin_report_unused_deps_off_test(name):
    """Asserts the resolved Kotlin toolchain has unused-deps reporting off."""
    _report_mode(name = name + "_subject")
    _report_off_test(
        name = name,
        size = "small",
        target_under_test = ":" + name + "_subject",
    )

def _compile_locale_impl(ctx):
    env = analysistest.begin(ctx)
    locales = [action.env.get("LC_CTYPE") for action in actions_with_mnemonic(env, "KotlinCompile")]
    asserts.equals(env, [ctx.attr.locale], locales)
    return analysistest.end(env)

_compile_locale_test = analysistest.make(
    _compile_locale_impl,
    attrs = {"locale": attr.string(mandatory = True)},
)

def kotlin_compile_locale_test(name, library):
    """Asserts kotlinc runs with the UTF-8 locale that every host of its OS has."""
    _compile_locale_test(
        name = name,
        size = "small",
        locale = on_os("C.UTF-8", macos = "en_US.UTF-8"),
        target_under_test = ":" + library + "_upstream",
    )
