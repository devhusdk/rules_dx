"""A test that runs a prebuilt executable and reserves its resource tags for the test action alone."""

load("//core:native_coverage.bzl", "dx_native_coverage_attrs", "dx_native_coverage_toolchains", "dx_native_coverage_tools", "dx_native_test_coverage")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:wrapper.bzl", "dx_data_coverage_aspect", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_runtime_dlls", "dx_runtime_dlls_attr", "dx_test_forward_kwargs")

visibility(["//..."])

_NATIVE = dx_language_spec(what = "native_test", quality_specs = [], allow_files = True)

def _native_test_coverage(ctx, upstream):
    if not hasattr(ctx.attr, "_profile_llvm_cov"):
        return dx_native_test_coverage(ctx, upstream, data = ctx.attr.data)
    return dx_native_test_coverage(
        ctx,
        upstream,
        llvm_cov = ctx.executable._profile_llvm_cov,
        llvm_profdata = ctx.executable._profile_llvm_profdata,
        tool_runfiles = ctx.runfiles().merge_all([
            ctx.attr._profile_llvm_cov[DefaultInfo].default_runfiles,
            ctx.attr._profile_llvm_profdata[DefaultInfo].default_runfiles,
        ]),
        data = ctx.attr.data,
        test_binary = True,
    )

def _profile_tool_attr(label):
    return attr.label(default = label, executable = True, allow_files = True, cfg = config.exec(exec_group = "test"))

def native_test_rule(llvm_cov = None, llvm_profdata = None):
    """Returns a native_test rule that merges and reports coverage with llvm_cov and llvm_profdata, for executables another LLVM than the cc toolchain's instruments."""
    tools = {}
    if llvm_cov != None:
        tools = {
            "_profile_llvm_cov": _profile_tool_attr(llvm_cov),
            "_profile_llvm_profdata": _profile_tool_attr(llvm_profdata),
        }
    return dx_executable_forward_rule(
        _NATIVE,
        "test",
        dx_forward_spec(
            extra_attrs = dx_lcov_merger_attr() | dx_native_coverage_attrs() | dx_runtime_dlls_attr() | tools,
            upstream_aspects = [dx_data_coverage_aspect],
            upstream_allow_files = True,
            sibling_files = dx_runtime_dlls,
            coverage_providers = _native_test_coverage,
            coverage_tools = dx_native_coverage_tools(),
            toolchains = dx_native_coverage_toolchains(),
        ),
    )

_native_forward_test = native_test_rule()

def native_test(name, src, visibility = None, test_rule = _native_forward_test, **kwargs):
    """A test running src, an executable target or a single executable file, with runtime_dlls beside it, that reserves the CPUs and memory its size implies; a test_rule from native_test_rule picks the LLVM tools its coverage uses."""
    test_rule(
        name = name,
        testonly = True,
        upstream = src,
        visibility = visibility,
        **(dx_test_forward_kwargs(kwargs) | dx_pick_kwargs(kwargs, ("data", "runtime_dlls"))),
    )
