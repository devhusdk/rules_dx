"""analysistest.make that gives the configured platforms a label edge."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility("public")

_REAL = [
    Label("//tools/platforms:" + name)
    for host in HOST_PLATFORMS
    for name in [host] + ["%s_%s" % (host, libc) for libc in PLATFORMS[host]["libc"]]
]

_EXEC_OPTIONS = [
    "//command_line_option:extra_execution_platforms",
    "//command_line_option:host_platform",
]

_OPTIONS = [
    "//command_line_option:platforms",
    "//command_line_option:extra_execution_platforms",
    "//command_line_option:host_platform",
]

def _canonical(value):
    if not value.startswith("@"):
        fail("platform_analysistest: platform %r is not canonical; pass str(Label(...)) so it resolves in the caller's repo" % value)
    return value

def analysistest_make(impl, **kwargs):
    """Like analysistest.make, but the test owns an empty InstrumentedFilesInfo so coverage never builds the target under test."""

    def wrapped(ctx):
        return impl(ctx) + [coverage_common.instrumented_files_info(ctx)]

    return analysistest.make(wrapped, **kwargs)

def platform_analysistest(impl, config_settings = {}, attrs = {}, cross_tests = False, **kwargs):
    """Like analysistest.make, plus a hidden `_platforms` attr so rdeps of each configured platform reaches the test; a real //tools/platforms exec or host platform needs cross_tests = True and every test gated by cross_tests_compatible_with."""
    platforms = []
    for option in _OPTIONS:
        value = config_settings.get(option, [])
        for platform in [value] if type(value) == "string" else value:
            if _canonical(platform) not in platforms:
                platforms.append(platform)
            if option in _EXEC_OPTIONS and not cross_tests and Label(platform) in _REAL:
                fail("platform_analysistest: exec or host platform %s is a real platform whose toolchains every host would fetch; pass cross_tests = True and set target_compatible_with = cross_tests_compatible_with(...) from //config:cross_tests.bzl on every test" % platform)
    edges = {}
    if platforms:
        edges["_platforms"] = attr.label_list(default = [Label(platform) for platform in platforms], providers = [platform_common.PlatformInfo])
    return analysistest_make(impl, attrs = dicts.add(attrs, edges), config_settings = config_settings, **kwargs)

def platform_target_test(check, **kwargs):
    """Like platform_analysistest, with an impl that runs check(env, target) against the target under test."""

    def impl(ctx):
        env = analysistest.begin(ctx)
        check(env, analysistest.target_under_test(env))
        return analysistest.end(env)

    return platform_analysistest(impl, **kwargs)

def platform_actions_test(check, **kwargs):
    """Like platform_analysistest, with an impl that runs check(env, actions) against the actions of the target under test."""

    def impl(ctx):
        env = analysistest.begin(ctx)
        check(env, analysistest.target_actions(env))
        return analysistest.end(env)

    return platform_analysistest(impl, **kwargs)
