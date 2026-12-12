"""A test that runs a prebuilt executable and carries the dx test_cpu and resource tags."""

load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_test_coverage")
load("//core:wrapper.bzl", "dx_data_coverage_aspect", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_test_forward_kwargs")

visibility(["//..."])

_NATIVE = dx_language_spec(what = "native_test", quality_specs = [], allow_files = True)

def _native_test_coverage(ctx, upstream):
    return dx_native_test_coverage(ctx, upstream, data = ctx.attr.data)

_native_forward_test = dx_executable_forward_rule(
    _NATIVE,
    "test",
    dx_forward_spec(
        extra_attrs = dx_lcov_merger_attr() | dx_native_coverage_attrs(),
        upstream_aspects = [dx_data_coverage_aspect],
        upstream_allow_files = True,
        coverage_providers = _native_test_coverage,
        toolchains = dx_native_coverage_toolchains(),
    ),
)

def native_test(name, src, visibility = None, **kwargs):
    """A test running src, an executable target or a single executable file, that reserves the CPUs and memory its size implies."""
    forward_kwargs = dx_test_forward_kwargs(kwargs)
    if kwargs.get("data", None) != None:
        forward_kwargs["data"] = kwargs["data"]
    _native_forward_test(
        name = name,
        testonly = True,
        upstream = src,
        visibility = visibility,
        **forward_kwargs
    )
