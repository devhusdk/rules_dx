"""skylib native_test behind a forwarder that carries the dx test_cpu and resource tags."""

load("@bazel_skylib//rules:native_binary.bzl", _native_test = "native_test")
load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_test_coverage")
load("//core:wrapper.bzl", "dx_data_coverage_aspect", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_wrap_test")

visibility(["//..."])

_NATIVE = dx_language_spec(what = "native_test", quality_specs = [], allow_files = True)

_native_forward_test = dx_executable_forward_rule(
    _NATIVE,
    "test",
    dx_forward_spec(
        extra_attrs = dx_lcov_merger_attr() | dx_native_coverage_attrs(),
        upstream_aspects = [dx_data_coverage_aspect],
        coverage_providers = dx_native_test_coverage,
        toolchains = dx_native_coverage_toolchains(),
    ),
)

def native_test(name, src, visibility = None, **kwargs):
    """A skylib native_test that reserves the CPUs and memory its size implies."""
    dx_wrap_test(name, _native_test, _native_forward_test, None, visibility = visibility, upstream_env = True, src = src, **kwargs)
