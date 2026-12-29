"""Minimal Java wrappers."""

load("@rules_java//java:defs.bzl", _java_binary = "java_binary", _java_library = "java_library", _java_plugin = "java_plugin", _java_test = "java_test")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:wrapper.bzl", "dx_language_spec", "dx_upstream_tags", "dx_without_warnings_attr", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//java/private:forward.bzl", "jvm_binary_forward_rule", "jvm_library_forward_rule", "jvm_test_forward_rule")
load("//java/private:jazzer.bzl", "jazzer_fuzz", "jazzer_target_class")
load("//java/private:jmh.bzl", "jmh_bench")
load("//java/private/quality:checks.bzl", "JAVA_CHECKS", "JAVA_SOURCE_SPECS")
load("//tools/docs/jvm:aspect.bzl", "JVM_DOCS_ATTRS", "jvm_library_docs")
load(":kwargs.bzl", "java_android_kwargs", "java_entry_class", "java_entry_error", "java_entry_kwargs", "java_javacopts_with_warnings_as_errors", "java_release_kwargs", "java_test_main_class", "junit_console_kwargs", "junit_runner_kwargs", "jvm_test_classes_kwargs")

visibility(["//java", "//kotlin/private", "//scala/private"])

_JMH_MAIN = "dx.bench.JmhRunner"

_TEST_RUNNER = "com.google.testing.junit.runner.BazelTestRunner"

_JAVA = dx_language_spec(what = "java_*", quality_specs = JAVA_SOURCE_SPECS, allow_files = True)

_java_library_forward = jvm_library_forward_rule(_JAVA, extra_attrs = JVM_DOCS_ATTRS)

_java_forward_binary = jvm_binary_forward_rule(_JAVA)

_java_forward_test = jvm_test_forward_rule(_JAVA)

def _java_entry_kwargs_or_fail(name, srcs, kwargs, attr):
    package = native.package_name()
    error = java_entry_error(name, srcs, package, kwargs, attr)
    if error:
        fail(error)
    return java_entry_kwargs(name, srcs, package, kwargs, attr)

java_plugin = _java_plugin

def java_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over java_library."""
    upstream_kwargs = java_android_kwargs(srcs, java_javacopts_with_warnings_as_errors(java_release_kwargs(kwargs)))
    dx_wrap(name, _java_library, _java_library_forward, srcs, visibility = visibility, checks = JAVA_CHECKS, outputs = {"docs": jvm_library_docs}, upstream_kwargs = upstream_kwargs, **dx_without_warnings_attr(kwargs))

def java_deploy_jar_target(name, visibility, kwargs, from_runtime_deps = False):
    """Declares <name>_deploy.jar for a wrapped JVM binary whose real rule is <name>_upstream."""
    common = dx_pick_kwargs(kwargs, ("deprecation", "testonly", "target_compatible_with"))
    actual = name + "_upstream"

    if from_runtime_deps:
        _java_binary(
            name = name + "_upstream_fat",
            main_class = kwargs.get("main_class"),
            runtime_deps = [":" + actual],
            tags = dx_upstream_tags(kwargs.get("tags")),
            visibility = ["//visibility:private"],
            **common,
        )
        actual = name + "_upstream_fat"
    native.filegroup(
        name = name + "_deploy.jar",
        srcs = [":" + actual + "_deploy.jar"],
        tags = kwargs.get("tags"),
        visibility = visibility,
        **common,
    )

def java_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Wrapper over java_binary that infers main_class."""
    upstream_kwargs = _java_entry_kwargs_or_fail(name, srcs, java_javacopts_with_warnings_as_errors(java_release_kwargs(kwargs)), "main_class")
    dx_wrap_binary(name, _java_binary, _java_forward_binary, srcs, visibility = visibility, checks = JAVA_CHECKS, upstream_kwargs = upstream_kwargs, **dx_without_warnings_attr(kwargs))
    java_deploy_jar_target(name, visibility, kwargs)

def java_test(name, *, srcs = None, visibility = None, **kwargs):
    """Wrapper over java_test that runs every test class in srcs without a test_class. runner junit_platform runs JUnit 5 and later."""
    kwargs, rejection = junit_runner_kwargs("java_test", name, kwargs)
    if rejection:
        fail(rejection)
    inferred_class = java_entry_class(name, srcs, native.package_name())
    selected_kwargs = jvm_test_classes_kwargs(name, srcs, java_javacopts_with_warnings_as_errors(java_release_kwargs(kwargs)), inferred_class)
    upstream_kwargs = _java_entry_kwargs_or_fail(name, srcs, selected_kwargs, "test_class")
    main_class = java_test_main_class(name, srcs, native.package_name(), kwargs, _TEST_RUNNER)
    if kwargs.get("use_testrunner") == False and main_class != None:
        upstream_kwargs = dict(upstream_kwargs, main_class = main_class)
    dx_wrap_test(
        name,
        _java_test,
        _java_forward_test,
        srcs,
        visibility = visibility,
        checks = JAVA_CHECKS,
        upstream_kwargs = junit_console_kwargs(upstream_kwargs),
        **dx_without_warnings_attr(kwargs),
    )

def java_jmh_test(name, *, runtime_deps, **kwargs):
    """The test target that runs the JMH runner, wrapped like java_test."""
    dx_wrap_test(
        name,
        _java_test,
        _java_forward_test,
        [],
        upstream_kwargs = dict(kwargs, main_class = _JMH_MAIN, use_testrunner = False, runtime_deps = runtime_deps),
        quality_srcs = [],
        **kwargs,
    )

def java_fuzz_test(name, *, srcs = None, target_class = None, deps = None, visibility = None, tags = None, **kwargs):
    """A Jazzer fuzz target plus a runner for dx fuzz."""
    target_class = jazzer_target_class("java_fuzz_test", name, srcs, target_class, native.package_name(), ".java")
    jazzer_fuzz(name, java_library, srcs, deps, target_class, visibility, tags, kwargs)

def java_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """Runs the JMH benchmarks in srcs and writes dx-bench.json for dx bench."""
    jmh_bench(name, java_library, java_jmh_test, srcs, deps or [], tags or [], kwargs)
