"""Analysis tests for the Scala toolchains rules_dx registers."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//scala:defs.bzl", "scala_library")
load("//scala/private/toolchain:config_extension.bzl", "SCALA_VERSION", "SCALA_VERSIONS")
load("//scala/private/toolchain:releases.bzl", "SCALA_RELEASES", "version_suffix")

visibility("private")

_SCALA_3_VERSION = [version for version in SCALA_VERSIONS if version.startswith("3.")][0]
_SCALA_TOOLCHAIN_TYPE = "@rules_scala//scala:toolchain_type"
_TESTING_TOOLCHAIN_TYPE = "@rules_scala//testing/toolchain:testing_toolchain_type"

_StatsFileInfo = provider(
    doc = "Whether the resolved Scala toolchain writes a stats file.",
    fields = {"enabled": "The `enable_stats_file` value."},
)

def _stats_file_impl(ctx):
    return [_StatsFileInfo(enabled = ctx.toolchains[_SCALA_TOOLCHAIN_TYPE].enable_stats_file)]

_stats_file = rule(
    implementation = _stats_file_impl,
    doc = "Returns whether the resolved Scala toolchain writes a stats file.",
    toolchains = [_SCALA_TOOLCHAIN_TYPE],
)

def _stats_file_off_impl(env, target):
    enabled = target[_StatsFileInfo].enabled
    asserts.false(env, enabled, "Scala toolchain writes a stats file; its compile time makes Scalac outputs differ between builds")

_stats_file_off_2_13_test = target_test(
    _stats_file_off_impl,
    config_settings = {str(Label("//config:toolchains")): True},
)

_stats_file_off_3_test = target_test(
    _stats_file_off_impl,
    config_settings = {
        str(Label("//config:toolchains")): True,
        str(Label("@rules_scala_config//:scala_version")): _SCALA_3_VERSION,
    },
)

def scala_stats_file_off_tests(name, size = "small"):
    """Asserts the Scala 2.13 and Scala 3 toolchains write no stats file."""
    _stats_file(name = name + "_subject")
    _stats_file_off_2_13_test(
        name = name + "_2_13",
        size = size,
        target_under_test = ":" + name + "_subject",
    )
    _stats_file_off_3_test(
        name = name + "_3",
        size = size,
        target_under_test = ":" + name + "_subject",
    )

_UnusedInfo = provider(
    doc = "The resolved Scala toolchain's scalac options.",
    fields = {"scalacopts": "The toolchain `scalacopts`."},
)

def _unused_impl(ctx):
    return [_UnusedInfo(scalacopts = ctx.toolchains[_SCALA_TOOLCHAIN_TYPE].scalacopts)]

_unused = rule(
    implementation = _unused_impl,
    doc = "Returns the resolved Scala toolchain's scalac options.",
    toolchains = [_SCALA_TOOLCHAIN_TYPE],
)

def _unused_not_downgraded_impl(env, target):
    copts = target[_UnusedInfo].scalacopts
    asserts.true(env, "-Wunused:imports,privates,locals,implicits" in copts, "the dx toolchain did not resolve")
    downgraded = [o for o in copts if o.startswith("-Wconf:") and "cat=unused" in o]
    asserts.equals(env, [], downgraded, "the Scala toolchain downgrades unused warnings, so -Werror cannot fail on them")

_unused_not_downgraded_test = target_test(
    _unused_not_downgraded_impl,
    config_settings = {str(Label("//config:toolchains")): True},
)

def scala_unused_not_downgraded_tests(name, size = "small"):
    """Asserts the Scala 2.13 toolchain leaves unused warnings at warning severity."""
    _unused(name = name + "_subject")
    _unused_not_downgraded_test(
        name = name,
        size = size,
        target_under_test = ":" + name + "_subject",
    )

_TestingInfo = provider(
    doc = "Whether a Scala testing toolchain resolved.",
    fields = {"resolved": "True when `ctx.toolchains` has the testing toolchain."},
)

def _testing_impl(ctx):
    return [_TestingInfo(resolved = ctx.toolchains[_TESTING_TOOLCHAIN_TYPE] != None)]

_testing = rule(
    implementation = _testing_impl,
    doc = "Returns whether a Scala testing toolchain resolved.",
    toolchains = [_TESTING_TOOLCHAIN_TYPE],
)

def _testing_resolved_impl(env, target):
    asserts.true(env, target[_TestingInfo].resolved, "no Scala testing toolchain resolved")

_testing_resolved_2_13_test = target_test(_testing_resolved_impl)

_testing_resolved_3_test = target_test(
    _testing_resolved_impl,
    config_settings = {str(Label("@rules_scala_config//:scala_version")): _SCALA_3_VERSION},
)

def scala_testing_toolchain_tests(name, size = "small"):
    """Asserts a testing toolchain resolves for Scala 2.13 and Scala 3."""
    _testing(name = name + "_subject")
    _testing_resolved_2_13_test(
        name = name + "_2_13",
        size = size,
        target_under_test = ":" + name + "_subject",
    )
    _testing_resolved_3_test(
        name = name + "_3",
        size = size,
        target_under_test = ":" + name + "_subject",
    )

_SCALA_VERSION = str(Label("@rules_scala_config//:scala_version"))

def _scala_version_transition_impl(_settings, attr):
    return {_SCALA_VERSION: attr.scala_version}

_scala_version_transition = transition(
    implementation = _scala_version_transition_impl,
    inputs = [],
    outputs = [_SCALA_VERSION],
)

_ScalaVersionInfo = provider(
    doc = "The requested and the resolved Scala version, whether the Scala toolchain is the dx semanticdb one, and whether a testing toolchain resolved.",
    fields = {
        "dx": "True when the Scala toolchain is rules_dx's semanticdb toolchain.",
        "requested": "The Scala version the target asks for.",
        "testing": "True when a testing toolchain resolved.",
        "version": "The Scala toolchain's `scala_version`.",
    },
)

def _scala_version_impl(ctx):
    toolchain = ctx.toolchains[_SCALA_TOOLCHAIN_TYPE]
    return [_ScalaVersionInfo(
        dx = toolchain.enable_semanticdb,
        requested = ctx.attr.scala_version,
        testing = ctx.toolchains[_TESTING_TOOLCHAIN_TYPE] != None,
        version = toolchain.scala_version,
    )]

_scala_version = rule(
    implementation = _scala_version_impl,
    cfg = _scala_version_transition,
    doc = "Returns which Scala toolchains resolve for a Scala version.",
    attrs = {"scala_version": attr.string(mandatory = True, doc = "The Scala version to resolve toolchains for.")},
    toolchains = [_SCALA_TOOLCHAIN_TYPE, _TESTING_TOOLCHAIN_TYPE],
)

def _version_resolves_impl(env, target):
    info = target[_ScalaVersionInfo]
    asserts.equals(env, info.requested, info.version)
    asserts.true(env, info.dx, "the dx semanticdb toolchain did not resolve")
    asserts.true(env, info.testing, "no Scala testing toolchain resolved")

_version_resolves_test = target_test(
    _version_resolves_impl,
    config_settings = {str(Label("//config:toolchains")): True},
)

def scala_version_resolves_tests(name, size):
    """Asserts the toolchains of every supported Scala version resolve."""
    for version in SCALA_RELEASES:
        subject = name + version_suffix(version) + "_subject"
        _scala_version(
            name = subject,
            scala_version = version,
        )
        _version_resolves_test(
            name = name + version_suffix(version),
            size = size,
            target_under_test = ":" + subject,
        )
    native.test_suite(
        name = name,
        tests = [name + version_suffix(version) for version in SCALA_RELEASES],
    )

_ScalacInfo = provider(
    doc = "The compiles of Scala libraries.",
    fields = {"argvs": "The arguments of each `Scalac` action."},
)

def _scalac_argvs_impl(target, _ctx):
    return [_ScalacInfo(argvs = [action.argv for action in target.actions if action.mnemonic == "Scalac"])]

_scalac_argvs = aspect(
    implementation = _scalac_argvs_impl,
    doc = "Returns the arguments of a library's `Scalac` actions.",
)

def _scalac_workers_impl(ctx):
    return [_ScalacInfo(argvs = [argv for library in ctx.attr.libraries for argv in library[_ScalacInfo].argvs])]

_scalac_workers = rule(
    implementation = _scalac_workers_impl,
    doc = "Returns the arguments of the `Scalac` actions of some libraries.",
    attrs = {"libraries": attr.label_list(mandatory = True, aspects = [_scalac_argvs], doc = "The libraries.")},
)

def _scalac_workers_test_impl(env, target):
    """Checks two compiles have the same startup arguments exactly when they use the same Scala version, and that no argument names a configuration."""
    runs = [
        (argv[argv.index("--ScalaVersion") + 1], argv[1:argv.index("--CurrentTarget")])
        for argv in target[_ScalacInfo].argvs
    ]
    asserts.equals(env, sorted(env.ctx.attr.versions), sorted([version for version, _ in runs]), "the Scala versions of the compiles")
    for index, (version, args) in enumerate(runs):
        asserts.equals(env, [], [arg for arg in args if "bazel-out/" in arg], "the workers of Scala %s start with a path of one configuration" % version)
        for other_version, other_args in runs[:index]:
            asserts.equals(env, version == other_version, args == other_args, "Scala %s and %s share workers only when they are the same version: %s and %s" % (version, other_version, args, other_args))

_scalac_workers_test = target_test(
    _scalac_workers_test_impl,
    attrs = {"versions": attr.string_list(mandatory = True, doc = "The Scala version of each compile.")},
    config_settings = {str(Label("//config:toolchains")): True},
)

def scala_scalac_workers_tests(name, size = "small"):
    """Asserts each Scala version has its own Scalac workers, which the libraries of that version share."""
    versions = list(SCALA_RELEASES) + [SCALA_VERSION]
    libraries = ["{}_{}".format(name, index) for index in range(len(versions))]
    for library, version in zip(libraries, versions):
        scala_library(
            name = library,
            testonly = True,
            srcs = ["ScalafixDep.scala"],
            scala_version = version,
            tags = ["manual"],
        )
    _scalac_workers(
        name = name + "_subject",
        testonly = True,
        libraries = [library + "_upstream" for library in libraries],
        tags = ["manual"],
    )
    _scalac_workers_test(
        name = name,
        size = size,
        target_under_test = ":" + name + "_subject",
        versions = versions,
    )
