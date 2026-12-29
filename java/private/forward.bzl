"""The forward rules the java, kotlin and scala wrappers share."""

load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_java//java/common:proguard_spec_info.bzl", "ProguardSpecInfo")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_run_environment", "dx_lcov_merger_attr", "dx_library_forward_rule")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

visibility(["//kotlin/private", "//scala/private"])

def _jvm_test_coverage(_ctx, upstream):
    if InstrumentedFilesInfo not in upstream:
        fail("upstream target has no InstrumentedFilesInfo: " + str(upstream.label))
    return struct(
        instrumented = upstream[InstrumentedFilesInfo],
        env = dx_forwarded_run_environment(upstream),
        runfiles = None,
    )

def jvm_library_forward_rule(language, required_providers = [], quiet_providers = [], extra_attrs = None):
    """Returns the library forward rule; required_providers adds (provider, name) pairs next to JavaInfo."""
    required = [(JavaInfo, "JavaInfo")] + required_providers
    return dx_library_forward_rule(
        language,
        dx_forward_spec(
            provides = [provider for provider, _ in required] + [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
            required_providers = required,
            upstream_providers = [[JavaInfo]],
            quiet_providers = [ProguardSpecInfo] + quiet_providers,
            extra_attrs = extra_attrs,
        ),
    )

def jvm_binary_forward_rule(language, quiet_providers = []):
    """Returns the binary forward rule; quiet_providers go next to JavaInfo."""
    return dx_executable_forward_rule(
        language,
        "executable",
        dx_forward_spec(
            upstream_providers = [[JavaInfo]],
            quiet_providers = [JavaInfo, java_common.JavaRuntimeClasspathInfo] + quiet_providers,
        ),
    )

def jvm_test_forward_rule(language, quiet_providers = []):
    """Returns the test forward rule, which forwards the upstream coverage."""
    return dx_executable_forward_rule(
        language,
        "test",
        dx_forward_spec(
            upstream_providers = [[JavaInfo]],
            extra_attrs = dx_lcov_merger_attr(),
            quiet_providers = [JavaInfo, java_common.JavaRuntimeClasspathInfo] + quiet_providers,
            coverage_providers = _jvm_test_coverage,
            runtime = "mandatory",
        ),
    )
