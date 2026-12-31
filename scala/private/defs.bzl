"""Minimal Scala wrappers."""

load("@rules_scala//scala:jars_to_labels.bzl", "JarsToLabelsInfo")
load("@rules_scala//scala:providers.bzl", "ScalaInfo")
load("@rules_scala//scala:scala.bzl", _scala_binary = "scala_binary", _scala_library = "scala_library", _scala_test = "scala_test")
load("@rules_scala//scala:semanticdb_provider.bzl", "SemanticdbInfo")
load("//core:wrapper.bzl", "dx_language_spec", "dx_prepend_flags", "dx_without_warnings_attr", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//java/private:defs.bzl", "java_deploy_jar_target", "java_jmh_test")
load("//java/private:forward.bzl", "jvm_binary_forward_rule", "jvm_library_forward_rule", "jvm_test_forward_rule")
load("//java/private:jazzer.bzl", "jazzer_fuzz", "jazzer_target_class")
load("//java/private:jmh.bzl", "jmh_bench_generated")
load("//java/private:kwargs.bzl", "java_release_kwargs", "junit_console_kwargs", "junit_runner_kwargs")
load("//scala/private/quality:checks.bzl", "SCALA_CHECKS", "SCALA_SOURCE_SPECS")
load("//scala/private/twirl:sources.bzl", "twirl_sources")
load("//tools/docs/scala:aspect.bzl", "SCALA_DOCS_ATTRS", "scala_library_docs")
load(":validate.bzl", "scala_scalacopts_with_warnings_as_errors")

visibility(["//scala"])

_SCALA = dx_language_spec(what = "scala_*", quality_specs = SCALA_SOURCE_SPECS, allow_files = True)

_SCALA_QUIET_PROVIDERS = [JarsToLabelsInfo, ScalaInfo, SemanticdbInfo]

_scala_library_forward = jvm_library_forward_rule(_SCALA, quiet_providers = _SCALA_QUIET_PROVIDERS, extra_attrs = SCALA_DOCS_ATTRS)

_scala_forward_binary = jvm_binary_forward_rule(_SCALA, quiet_providers = _SCALA_QUIET_PROVIDERS)

_scala_forward_test = jvm_test_forward_rule(_SCALA, quiet_providers = _SCALA_QUIET_PROVIDERS)

_RUNNERS = {
    "junit_platform": struct(
        library = Label("//scala/private/testing:junit_platform_runner"),
        main_class = "dx.scala.JUnitPlatformRunner",
    ),
    "sbt": struct(
        library = Label("//scala/private/testing:sbt_runner"),
        main_class = "dx.scala.SbtRunner",
    ),
}

def _scala_upstream_kwargs(kwargs):
    if "runtime_deps" in kwargs:
        kwargs = dict(kwargs, unused_dependency_checker_ignored_targets = kwargs.get("unused_dependency_checker_ignored_targets", []) + kwargs["runtime_deps"])
    return java_release_kwargs(scala_scalacopts_with_warnings_as_errors(kwargs))

def scala_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over scala_library."""
    dx_wrap(name, _scala_library, _scala_library_forward, srcs, visibility = visibility, checks = SCALA_CHECKS, outputs = {"docs": scala_library_docs}, upstream_kwargs = _scala_upstream_kwargs(kwargs), **dx_without_warnings_attr(kwargs))

_TWIRL_WCONF = "-Wconf:msg=%s:s" % "|".join([
    "[Uu]nused import",
    "possible missing interpolator",
    "a type was inferred to be",
])

def twirl_library(name, *, srcs, template_package = "", imports = [], visibility = None, **kwargs):
    """Compiles Twirl templates to a Scala library. deps needs the twirl-api library of your project."""
    twirl_sources(
        name = name + "_sources",
        srcs = srcs,
        imports = imports,
        tags = ["manual"],
        template_package = template_package,
        visibility = ["//visibility:private"],
        **{key: kwargs[key] for key in ("compatible_with", "restricted_to", "target_compatible_with", "testonly") if key in kwargs},
    )
    kwargs = dx_prepend_flags(kwargs, "scalacopts", [_TWIRL_WCONF])
    dx_wrap(name, _scala_library, _scala_library_forward, [name + "_sources"], visibility = visibility, quality_srcs = srcs, checks = SCALA_CHECKS, outputs = {"docs": scala_library_docs}, upstream_kwargs = _scala_upstream_kwargs(kwargs), **dx_without_warnings_attr(kwargs))

def scala_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over scala_binary. -Werror is on unless warnings_as_errors is False."""
    dx_wrap_binary(name, _scala_binary, _scala_forward_binary, srcs, visibility = visibility, checks = SCALA_CHECKS, upstream_kwargs = _scala_upstream_kwargs(kwargs), **dx_without_warnings_attr(kwargs))
    java_deploy_jar_target(name, visibility, kwargs)

def scala_test(name, *, srcs = None, visibility = None, **kwargs):
    """Runs ScalaTest suites. runner junit_platform runs JUnit 5 and later; runner sbt runs the test frameworks of sbt."""
    kwargs, rejection = junit_runner_kwargs("scala_test", name, kwargs, _RUNNERS)
    if rejection:
        fail(rejection)
    dx_wrap_test(
        name,
        _scala_test,
        _scala_forward_test,
        srcs,
        visibility = visibility,
        checks = SCALA_CHECKS,
        upstream_kwargs = junit_console_kwargs(_scala_upstream_kwargs(kwargs)),
        **dx_without_warnings_attr(kwargs),
    )

def scala_fuzz_test(name, *, srcs = None, target_class = None, deps = None, visibility = None, tags = None, **kwargs):
    """A Jazzer fuzz target plus a `<name>_run` runner for `dx fuzz`."""
    target_class = jazzer_target_class("scala_fuzz_test", name, srcs, target_class, native.package_name(), ".scala")
    jazzer_fuzz(name, scala_library, srcs, deps, target_class, visibility, tags, kwargs)

def scala_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """Runs the JMH benchmarks in Scala srcs and writes dx-bench.json for dx bench."""
    jmh_bench_generated(name, scala_library, java_jmh_test, srcs, deps or [], tags or [], kwargs)
