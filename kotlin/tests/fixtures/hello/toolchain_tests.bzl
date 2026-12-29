"""Analysis tests of the resolved Kotlin toolchain and the actions it runs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "on_os")
load("//core/testing:defs.bzl", "coverage_subject_settings", "target_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic", "single_action")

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

def _coverage_runner_impl(ctx):
    env = analysistest.begin(ctx)
    runfiles = [f.basename for f in analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()]
    asserts.true(env, any([name.startswith("JacocoCoverage") for name in runfiles]), str(runfiles))
    return analysistest.end(env)

_coverage_runner_test = analysistest.make(
    _coverage_runner_impl,
    config_settings = coverage_subject_settings(),
)

def kotlin_binary_coverage_runner_test(name, binary):
    """Asserts a Kotlin binary built under coverage carries the Jacoco runner its launcher starts."""
    _coverage_runner_test(
        name = name,
        size = "small",
        target_under_test = binary,
    )

def _jvm_level_impl(env, _target):
    want = env.ctx.attr.level
    kotlinc = single_action(env, "KotlinCompile")
    javac = single_action(env, "Javac")
    if kotlinc:
        asserts.equals(env, [want], _values_after(kotlinc.argv, "--kotlin_jvm_target"), "level of the Kotlin sources")
    if javac:
        asserts.equals(env, want, _values_after(javac.argv, "-target")[-1], "level of the Java sources")

def _values_after(argv, flag):
    return [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == flag]

_JVM_LEVEL_ATTRS = {"level": attr.string(mandatory = True, doc = "The Java version both compiles must target.")}

_java_language_version_level_test = target_test(
    _jvm_level_impl,
    attrs = _JVM_LEVEL_ATTRS,
    config_settings = {"//command_line_option:java_language_version": "21"},
)

_toolchain_level_test = target_test(
    _jvm_level_impl,
    attrs = _JVM_LEVEL_ATTRS,
    config_settings = {
        "//command_line_option:extra_toolchains": str(Label("//kotlin/tests/fixtures/jvm11_toolchain")),
        "//command_line_option:java_language_version": "21",
    },
)

_project_opts_level_test = target_test(
    _jvm_level_impl,
    attrs = _JVM_LEVEL_ATTRS,
    config_settings = {str(Label("//kotlin:kotlinc_opts")): str(Label("//kotlin/tests/fixtures/hello:jvm21_opts"))},
)

def kotlin_jvm_level_tests(name, library):
    """Asserts Kotlin and Java sources compile for the Java language version, and for the toolchain's own jvm_target when it has one."""
    _java_language_version_level_test(
        name = name + "_default_test",
        size = "small",
        level = "21",
        target_under_test = ":" + library + "_upstream",
    )
    _toolchain_level_test(
        name = name + "_toolchain_test",
        size = "small",
        level = "11",
        target_under_test = ":" + library + "_upstream",
    )
    _project_opts_level_test(
        name = name + "_project_opts_test",
        size = "small",
        level = "21",
        target_under_test = ":" + library + "_upstream",
    )
