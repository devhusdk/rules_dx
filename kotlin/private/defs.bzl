"""Minimal Kotlin wrappers."""

load("@rules_kotlin//kotlin:core.bzl", "kt_kotlinc_options")
load("@rules_kotlin//kotlin:jvm.bzl", _kt_jvm_binary = "kt_jvm_binary", _kt_jvm_library = "kt_jvm_library", _kt_jvm_test = "kt_jvm_test")
load("@rules_kotlin//kotlin/internal:defs.bzl", "KtJvmInfo")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:wrapper.bzl", "dx_language_spec", "dx_warnings_as_errors", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//java/private:defs.bzl", "java_deploy_jar_target", "java_jmh_test")
load("//java/private:forward.bzl", "jvm_binary_forward_rule", "jvm_library_forward_rule", "jvm_test_forward_rule")
load("//java/private:jazzer.bzl", "jazzer_fuzz", "jazzer_target_class")
load("//java/private:jmh.bzl", "jmh_bench_generated")
load("//java/private:kwargs.bzl", "java_select_at_17", "junit_console_kwargs", "junit_runner_kwargs", "jvm_android_kwargs", "jvm_test_classes_kwargs")
load("//kotlin/private/quality:checks.bzl", "KOTLIN_CHECKS", "KOTLIN_SOURCE_SPECS")
load("//tools/docs/kotlin:aspect.bzl", "KOTLIN_DOCS_ATTRS", "kotlin_library_docs")
load(":javac_opts.bzl", "kotlin_javac_options")
load(":kwargs.bzl", "kotlin_has_own_javac_opts", "kotlin_has_own_opts", "kotlin_kotlinc_opts_with_warnings_as_errors", "kotlin_rule_kwargs", "kotlin_test_class", "kotlin_test_entry_error", "kotlin_test_entry_kwargs")
load(":opt_in.bzl", "kotlin_opt_in_options")

visibility(["//kotlin"])

_KOTLIN = dx_language_spec(what = "kotlin_*", quality_specs = KOTLIN_SOURCE_SPECS, allow_files = True)

_kotlin_library_forward = jvm_library_forward_rule(_KOTLIN, required_providers = [(KtJvmInfo, "KtJvmInfo")], extra_attrs = KOTLIN_DOCS_ATTRS)

_kotlin_forward_binary = jvm_binary_forward_rule(_KOTLIN, quiet_providers = [KtJvmInfo])

_kotlin_forward_test = jvm_test_forward_rule(_KOTLIN, quiet_providers = [KtJvmInfo])

def _kotlin_declare_warnings_as_errors_opts(name, kwargs):
    """Declares the per-target options rules: javac's when javac_opts or kotlinc_opts is set, kotlinc's when kotlinc_opts or warnings_as_errors is."""
    common = dx_pick_kwargs(kwargs, ("tags", "testonly", "target_compatible_with"))
    if kotlin_has_own_javac_opts(kwargs):
        kotlin_javac_options(
            name = name + "_javac_opts",
            base = kwargs.get("javac_opts") or Label("//kotlin/private:javac_defaults"),
            kotlinc_opts = kwargs.get("kotlinc_opts") or Label("//kotlin:kotlinc_opts"),
            release = java_select_at_17("17", ""),
            visibility = ["//visibility:private"],
            **common,
        )
    if not kotlin_has_own_opts(kwargs):
        return
    base = kwargs.get("kotlinc_opts") or Label("//kotlin:kotlinc_opts")
    if kwargs.get("opt_in"):
        kotlin_opt_in_options(
            name = name + "_opt_in",
            base = base,
            opt_in = kwargs["opt_in"],
            visibility = ["//visibility:private"],
            **common,
        )
        base = ":" + name + "_opt_in"
    kt_kotlinc_options(
        name = name + "_kotlinc_opts",
        base = base,
        visibility = ["//visibility:private"],
        warn = dx_warnings_as_errors(kwargs, "error", None)[1],
        **common,
    )

def kotlin_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over kt_jvm_library."""
    _kotlin_declare_warnings_as_errors_opts(name, kwargs)
    upstream_kwargs = jvm_android_kwargs(srcs, kotlin_kotlinc_opts_with_warnings_as_errors(name, kwargs))
    dx_wrap(name, _kt_jvm_library, _kotlin_library_forward, srcs, visibility = visibility, checks = KOTLIN_CHECKS, outputs = {"docs": kotlin_library_docs}, upstream_kwargs = upstream_kwargs, **kotlin_rule_kwargs(kwargs))

def kotlin_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over kt_jvm_binary. Warnings are errors unless warnings_as_errors is False."""
    _kotlin_declare_warnings_as_errors_opts(name, kwargs)
    dx_wrap_binary(name, _kt_jvm_binary, _kotlin_forward_binary, srcs, visibility = visibility, checks = KOTLIN_CHECKS, upstream_kwargs = kotlin_kotlinc_opts_with_warnings_as_errors(name, kwargs), **kotlin_rule_kwargs(kwargs))
    java_deploy_jar_target(name, visibility, kwargs, from_runtime_deps = True)

def kotlin_test(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps kt_jvm_test with warnings as errors and runs every test class in srcs without a test_class. runner junit_platform runs JUnit 5 and later."""
    package = native.package_name()
    runner = kwargs.get("runner")
    kwargs, rejection = junit_runner_kwargs("kotlin_test", name, kwargs)
    selected_kwargs = jvm_test_classes_kwargs(name, srcs, kotlin_kotlinc_opts_with_warnings_as_errors(name, kwargs), kotlin_test_class(name, srcs, package))
    entry_error = kotlin_test_entry_error(name, srcs, package, dict(selected_kwargs, runner = runner))
    if rejection or entry_error:
        fail(rejection or entry_error)
    _kotlin_declare_warnings_as_errors_opts(name, kwargs)
    upstream_kwargs = kotlin_test_entry_kwargs(name, srcs, package, selected_kwargs)
    dx_wrap_test(
        name,
        _kt_jvm_test,
        _kotlin_forward_test,
        srcs,
        visibility = visibility,
        checks = KOTLIN_CHECKS,
        upstream_kwargs = junit_console_kwargs(upstream_kwargs),
        **kotlin_rule_kwargs(kwargs),
    )

def kotlin_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """Runs the JMH benchmarks in Kotlin srcs and writes dx-bench.json for dx bench."""
    jmh_bench_generated(name, kotlin_library, java_jmh_test, srcs, deps or [], tags or [], kwargs)

def kotlin_fuzz_test(name, *, srcs = None, target_class = None, deps = None, visibility = None, tags = None, **kwargs):
    """A Jazzer fuzz target plus a `<name>_run` runner for `dx fuzz`."""
    target_class = jazzer_target_class("kotlin_fuzz_test", name, srcs, target_class, native.package_name(), ".kt")
    jazzer_fuzz(name, kotlin_library, srcs, deps, target_class, visibility, tags, kwargs)
