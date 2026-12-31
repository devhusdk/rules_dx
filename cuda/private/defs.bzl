"""Minimal CUDA wrappers that compile with the pinned nvcc."""

load("@dx_cuda_license//:accepted.bzl", "ACCEPTED")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cuda//cuda:defs.bzl", _cuda_library = "cuda_library", _cuda_objects = "cuda_objects")
load("@rules_cuda//cuda/private:providers.bzl", "CudaInfo")
load("//cc/private:defs.bzl", "CC_TEST_COVERAGE_ATTRS", "CC_TEST_COVERAGE_TOOLCHAINS", "declare_cc_binary", "declare_cc_test")
load("//core:cells.bzl", "unsupported")
load("//core:debug_symbols.bzl", "dx_debug_symbols")
load("//core:entry.bzl", "dx_require_plain_list")
load("//core:fuzz_bench.bzl", "dx_bench_test", "dx_public_tags")
load("//core:native_test.bzl", "native_test")
load("//core:platform_key.bzl", "on_windows", "only_on")
load("//core:platform_support.bzl", "compatible_with")
load("//core:resources.bzl", "dx_without_resource_tags")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_declare_checked", "dx_declare_library", "dx_dict", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_list", "dx_prepend_flags", "dx_private_dep_rule", "dx_split_output_kwargs", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_upstream_dlls", "dx_upstream_tags", "dx_warnings_flags", "dx_without_platform_kwargs", "dx_wrap_forward_kwargs")
load("//core/modules:cuda.bzl", "CUDA_VERSION")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "UPSTREAM_CC_CLASS_EXTENSIONS")
load("//cuda/private:checks.bzl", "CUDA_CHECKS", "CUDA_SOURCE_SPECS")
load("//cuda/private:components.bzl", _cuda_component_library = "cuda_component_library")
load("//cuda/private/toolchain:check.bzl", "cuda_check", "cuda_gpu_check")
load("//cuda/private/toolchain:settings.bzl", "PLATFORM_SUPPORT")
load("//cuda/private/toolchain:toolkit_check.bzl", "NEEDS_TOOLCHAIN_ON_WINDOWS")
load("//cuda/private/toolchain:transition.bzl", "cuda_host_transition")
load("//tools/docs/cc:aspect.bzl", "CC_DOCS_ATTRS", "cc_library_docs")

visibility(["//cuda", "//cuda/private/gpu", "//cuda/tests", "//cuda/tests/conformance", "//cuda/tests/fixtures/cuda_app/checks"])

cuda_component_library = _cuda_component_library

# Why: the Windows settings resolve the toolchain, which fetches the toolkit, so no gate reads them until the EULA is accepted.
CUDA_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT) + NEEDS_TOOLCHAIN_ON_WINDOWS if ACCEPTED else unsupported("cuda_without_eula")

_CUDA_SRCS = [".cu"]
_CUDA_HDRS = [".cuh", ".h", ".hh", ".hpp", ".hxx"]

_CUDA = dx_language_spec(what = "cuda_*", quality_specs = CUDA_SOURCE_SPECS, allow_files = _CUDA_SRCS + _CUDA_HDRS)

_cuda_library_forward = dx_library_forward_rule(
    _CUDA,
    dx_forward_spec(
        provides = [
            CcInfo,
            CudaInfo,
            DefaultInfo,
            InstrumentedFilesInfo,
            QualitySourcesInfo,
        ],
        required_providers = [(CcInfo, "CcInfo"), (CudaInfo, "CudaInfo")],
        upstream_providers = [[CcInfo, CudaInfo]],
        extra_attrs = CC_DOCS_ATTRS | {
            "hdrs": attr.label_list(
                doc = "Header files exported with the CUDA library.",
                allow_files = _CUDA_HDRS,
            ),
            "check": attr.label(
                doc = "Generated check target that validates the CUDA architectures.",
                mandatory = True,
                cfg = cuda_host_transition,
            ),
            "host_compiler": attr.string(doc = "The //cc:compiler nvcc compiles with; empty keeps the current one."),
            "_toolkit_check": attr.label(default = Label("//cuda/private/toolchain:toolkit_check"), cfg = cuda_host_transition),
        },
        runtime = "besteffort",
        extra_quality_attrs = ["hdrs"],
        upstream_cfg = cuda_host_transition,
    ),
)

_HOST_COMPILER = on_windows("msvc", "")

MSVC_LINK_ON_WINDOWS = select({
    Label("//cuda/private/toolchain:windows_toolchain_without_msvc"): unsupported("cuda_library_without_msvc"),
    "//conditions:default": [],
}) if ACCEPTED else []

_CUDA_HOST = dx_language_spec(what = "cuda_*", quality_specs = [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp")], allow_files = True)

_HOST_COMPILER_ATTR = {
    "host_compiler": attr.string(doc = "The //cc:compiler the executable and its CUDA deps build with; empty keeps the current one."),
}

_cuda_binary_forward = dx_executable_forward_rule(
    _CUDA_HOST,
    "executable",
    dx_forward_spec(
        upstream_providers = [[CcInfo]],
        quiet_providers = [CcInfo],
        extra_attrs = _HOST_COMPILER_ATTR,
        upstream_cfg = cuda_host_transition,
        sibling_files = dx_upstream_dlls,
    ),
)

_cuda_forward_test = dx_executable_forward_rule(
    _CUDA_HOST,
    "test",
    dx_forward_spec(
        upstream_providers = [[CcInfo]],
        quiet_providers = [CcInfo],
        extra_attrs = _HOST_COMPILER_ATTR | CC_TEST_COVERAGE_ATTRS,
        upstream_cfg = cuda_host_transition,
        toolchains = CC_TEST_COVERAGE_TOOLCHAINS,
        runtime = "mandatory",
        sibling_files = dx_upstream_dlls,
    ),
)

_EMPTY_SRCS = on_windows([Label("//cuda/private/toolchain:empty.cu")], [])

_UPSTREAM_ONLY_UNDER_TRANSITION = only_on([Label("//cuda/private/settings:static_runtime_enabled")]) if ACCEPTED else []

_ALLOW_UNSUPPORTED_COMPILER = select({
    Label("//cc:gcc_selected"): [],
    "//conditions:default": ["nvcc_allow_unsupported_compiler"],
})

def _cuda_features(features):
    return (features or []) + ["nvcc_relative_source_path"] + _ALLOW_UNSUPPORTED_COMPILER

_NVCC_WARNINGS = ["-Wreorder", "-Wdefault-stream-launch", "-Wext-lambda-captures-this", "--display-error-number"]

_NVCC_FLAGS = _NVCC_WARNINGS + ["--objdir-as-tempdir"]

# Why: -Wpedantic is missing because every line directive nvcc writes fails it.
_HOST_WARNINGS = on_windows([], ["-Wall", "-Wextra", "-Wshadow", "-Wconversion", "-Wcast-qual", "-Wundef"])

_MSVC_HOST_FLAGS = on_windows(["-std=c++17", "-Xcompiler=/Zc:preprocessor"], [])

def _cuda_copts(kwargs):
    """Returns kwargs with the dx nvcc and host compiler warnings, -Werror unless warnings_as_errors is off, and the user copts to check."""
    checked = struct(copts = kwargs.get("copts") or [], host_copts = kwargs.get("host_copts") or [])
    out = dx_prepend_flags(kwargs, "copts", _NVCC_FLAGS + _MSVC_HOST_FLAGS)
    out = dx_warnings_flags(out, "copts", ["-Werror=all-warnings,cross-execution-space-call"])
    return dx_prepend_flags(out, "host_copts", _HOST_WARNINGS), checked

def _cuda_library_compatible_with(target_compatible_with):
    return cuda_target_compatible_with(target_compatible_with) + MSVC_LINK_ON_WINDOWS

def cuda_target_compatible_with(target_compatible_with):
    """Returns the target constraints of a dx CUDA target."""
    return (target_compatible_with or []) + CUDA_COMPATIBLE_WITH if ACCEPTED else CUDA_COMPATIBLE_WITH

def _is_header(src):
    path = src.name if type(src) == "Label" else src
    return any([path.endswith(extension) for extension in _CUDA_HDRS])

def cuda_split_srcs(srcs):
    """Splits sources into the nvcc part and the host C/C++ part; private headers are in both."""
    device = []
    host = []
    for src in srcs or []:
        path = src.name if type(src) == "Label" else src
        if path.endswith(".cu") or path.endswith(".cuh"):
            device.append(src)
        else:
            host.append(src)
    if device:
        device = device + [src for src in host if _is_header(src)]
    return device, host

_OUTPUTS = {"docs": cc_library_docs}

def _checked_forward(name, srcs, gpu_archs, hdrs, checked_copts, compatible, visibility, tags, kwargs, outputs = None, options = {}):
    """Declares the arch and copt check of one nvcc target and the dx target that forwards its upstream."""
    cuda_check(
        name = name + "_cuda_check",
        archs = gpu_archs,
        copts = checked_copts.copts,
        host_copts = checked_copts.host_copts,
        tags = ["manual"],
        target_compatible_with = compatible,
        testonly = kwargs.get("testonly", None),
        visibility = ["//visibility:private"],
    )
    dx_declare_library(
        _cuda_library_forward,
        name = name,
        checks = CUDA_CHECKS,
        outputs = outputs,
        upstream = name + "_upstream",
        check = name + "_cuda_check",
        host_compiler = _HOST_COMPILER,
        srcs = srcs,
        hdrs = hdrs or [],
        visibility = visibility,
        **(dx_wrap_forward_kwargs(dict(kwargs, tags = tags, target_compatible_with = compatible)) | options),
    )

def cuda_library(name, srcs, gpu_archs, hdrs = None, visibility = None, tags = None, target_compatible_with = None, rdc = False, **kwargs):
    """Minimal wrapper over rules_cuda cuda_library; gpu_archs is required and rdc enables relocatable device code."""
    options, kwargs = dx_split_output_kwargs(_OUTPUTS, kwargs)
    features = _cuda_features(kwargs.pop("features", None))
    kwargs, checked_copts = _cuda_copts(kwargs)
    compatible = _cuda_library_compatible_with(target_compatible_with)
    _cuda_library(
        name = name + "_upstream",
        srcs = srcs if srcs else _EMPTY_SRCS,
        hdrs = hdrs or [],
        archs = gpu_archs,
        rdc = rdc,
        tags = dx_upstream_tags(tags),
        target_compatible_with = compatible + _UPSTREAM_ONLY_UNDER_TRANSITION,
        visibility = ["//visibility:private"],
        features = features,
        **dx_without_platform_kwargs(kwargs),
    )
    _checked_forward(name, srcs, gpu_archs, hdrs, checked_copts, compatible, visibility, tags, kwargs, _OUTPUTS, options)

def cuda_objects(name, srcs, gpu_archs, hdrs = None, deps = None, visibility = None, tags = None, target_compatible_with = None, **kwargs):
    """Compiles .cu sources to relocatable device objects for the deps of an rdc cuda_library."""
    features = _cuda_features(kwargs.pop("features", None))
    kwargs, checked_copts = _cuda_copts(kwargs)
    compatible = _cuda_library_compatible_with(target_compatible_with)
    _cuda_objects(
        name = name + "_upstream",
        srcs = srcs,
        hdrs = hdrs or [],
        archs = gpu_archs,
        deps = dx_list(deps) + [Label("@rules_cuda//cuda:runtime")],
        tags = dx_upstream_tags(tags),
        target_compatible_with = compatible + _UPSTREAM_ONLY_UNDER_TRANSITION,
        visibility = ["//visibility:private"],
        features = features,
        **dx_without_platform_kwargs(kwargs),
    )
    _checked_forward(name, srcs, gpu_archs, hdrs, checked_copts, compatible, visibility, tags, kwargs)

def _cuda_executable(cc_rule, forward_rule, test, name, srcs, gpu_archs, deps, hdrs, visibility, tags, target_compatible_with, kwargs, library_tags = None, rdc = False, cuda_copts = None, executable_compatible_with = [], library_alwayslink = False):
    dx_require_plain_list("cuda", name, "srcs", srcs)
    device, host = cuda_split_srcs(srcs)
    library_tags = library_tags if library_tags != None else tags
    compatible = cuda_target_compatible_with(target_compatible_with)
    cuda_library(
        name = name + "_cuda",
        srcs = device,
        hdrs = hdrs,
        gpu_archs = gpu_archs,
        rdc = rdc,
        deps = deps,
        alwayslink = library_alwayslink,
        defines = kwargs.get("defines", []),
        local_defines = kwargs.get("local_defines", []),
        includes = kwargs.get("includes", []),
        features = kwargs.get("features", []),
        copts = cuda_copts or [],
        warnings_as_errors = kwargs.get("warnings_as_errors", None),
        tags = dx_public_tags(name, dx_without_resource_tags(library_tags) if test else library_tags),
        target_compatible_with = compatible,
        testonly = kwargs.get("testonly", None),
        visibility = ["//visibility:private"],
    )
    if not host:
        kwargs["linkopts"] = kwargs.get("linkopts", []) + on_windows(["/IGNORE:4001"], [])
    kwargs["deps"] = (deps or []) + [name + "_cuda"]
    kwargs["tags"] = tags
    kwargs["target_compatible_with"] = compatible + executable_compatible_with
    upstream_kwargs = dict(kwargs)
    upstream_kwargs["target_compatible_with"] = kwargs["target_compatible_with"] + _UPSTREAM_ONLY_UNDER_TRANSITION
    if test:
        upstream_kwargs = dx_test_upstream_kwargs(upstream_kwargs, srcs = host, upstream_env = True)
        forward_kwargs = dx_test_forward_kwargs(kwargs, run_env = False)
        forward_kwargs["testonly"] = True
    else:
        upstream_kwargs = dx_binary_upstream_kwargs(upstream_kwargs, host)
        forward_kwargs = dx_binary_forward_kwargs(kwargs)
    cc_rule(name = name + "_upstream", **upstream_kwargs)
    dx_declare_checked(
        forward_rule,
        name = name,
        checks = CUDA_CHECKS,
        upstream = name + "_upstream",
        srcs = host,
        host_compiler = _HOST_COMPILER,
        visibility = visibility,
        **forward_kwargs,
    )

def cuda_binary(name, *, srcs, gpu_archs, deps = None, hdrs = None, visibility = None, tags = None, target_compatible_with = None, rdc = False, cuda_copts = None, **kwargs):
    """Compiles .cu sources with nvcc and links them into a cc_binary; cuda_copts go to nvcc."""
    _cuda_executable(declare_cc_binary, _cuda_binary_forward, False, name, srcs, gpu_archs, deps, hdrs, visibility, tags, target_compatible_with, kwargs, rdc = rdc, cuda_copts = cuda_copts)
    dx_debug_symbols(name, kwargs | {"tags": tags}, visibility = visibility)

_GPU_TAGS = ["requires-gpu", "resources:gpu:1"]

GPU_DECLARED = select({
    Label("//cuda:gpu_undeclared"): unsupported("cuda_without_gpu"),
    "//conditions:default": [],
}) if ACCEPTED else []

def cuda_gpu_env(min_compute_capability, min_driver):
    """Returns the env a GPU cuda_test binary reads its declared requirements from."""
    return {
        "DX_GPU_MIN_CC": min_compute_capability,
        "DX_GPU_MIN_DRIVER": min_driver,
        "DX_GPU_RUNTIME": CUDA_VERSION,
    }

_cuda_gpu_main = dx_private_dep_rule(
    Label("//cuda/private/gpu:gpu_main"),
    [CcInfo, CudaInfo, DefaultInfo, InstrumentedFilesInfo, OutputGroupInfo],
    "Provides the GPU test entry point cuda_test links.",
)

def cuda_test(name, *, srcs, gpu_archs, deps = None, hdrs = None, visibility = None, tags = None, target_compatible_with = None, rdc = False, min_compute_capability = None, min_driver = None, env = None, data = None, cuda_copts = None, **kwargs):
    """Compiles .cu sources into a cc_test; min_compute_capability and min_driver make it a GPU test."""
    if (min_compute_capability == None) != (min_driver == None):
        fail("cuda_test //{}:{}: set both min_compute_capability and min_driver for a GPU test".format(native.package_name(), name))
    if min_compute_capability == None:
        if env != None:
            kwargs["env"] = env
        if data != None:
            kwargs["data"] = data
        kwargs["testonly"] = True
        _cuda_executable(declare_cc_test, _cuda_forward_test, True, name, srcs, gpu_archs, deps, hdrs, visibility, tags, target_compatible_with, kwargs, rdc = rdc, cuda_copts = cuda_copts)
        return
    compatible = cuda_target_compatible_with(target_compatible_with)
    cuda_gpu_check(
        name = name + "_gpu_check",
        archs = gpu_archs,
        min_compute_capability = min_compute_capability,
        min_driver = min_driver,
        tags = ["manual"],
        target_compatible_with = compatible,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    _cuda_gpu_main(
        name = name + "_gpu_main",
        testonly = True,
        tags = dx_upstream_tags(tags),
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
    )
    user_tags = list(tags or [])
    kwargs["testonly"] = True
    kwargs["env"] = dx_dict(env) | cuda_gpu_env(min_compute_capability, min_driver)
    kwargs["data"] = dx_list(data) + [name + "_gpu_check"]
    _cuda_executable(
        declare_cc_test,
        _cuda_forward_test,
        True,
        name,
        srcs,
        gpu_archs,
        dx_list(deps) + [":" + name + "_gpu_main"],
        hdrs,
        visibility,
        user_tags + [tag for tag in _GPU_TAGS if tag not in user_tags],
        target_compatible_with,
        kwargs,
        library_tags = user_tags,
        rdc = rdc,
        cuda_copts = cuda_copts,
        executable_compatible_with = GPU_DECLARED,
    )

def _cuda_bench_binary(name, *, srcs, gpu_archs, deps = None, hdrs = None, visibility = None, tags = None, target_compatible_with = None, rdc = False, cuda_copts = None, **kwargs):
    _cuda_executable(declare_cc_binary, _cuda_binary_forward, False, name, srcs, gpu_archs, deps, hdrs, visibility, tags, target_compatible_with, kwargs, rdc = rdc, cuda_copts = cuda_copts, library_alwayslink = True)
    dx_debug_symbols(name, kwargs | {"tags": tags}, visibility = visibility)

def cuda_bench(name, *, srcs, gpu_archs, deps = None, tags = None, visibility = None, **kwargs):
    """Compiles an nvbench benchmark from .cu sources for dx bench; NVBENCH_MAIN is optional."""
    dx_bench_test(
        name,
        _cuda_bench_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {
            "deps": dx_list(deps) + [Label("@nvbench//:main")],
            "gpu_archs": gpu_archs,
            "srcs": srcs,
        },
        compatible_with = GPU_DECLARED,
        runner_kwargs = {"src": Label("//cuda/private/bench:bench_run")},
        pass_binary = True,
        runner_tags = _GPU_TAGS,
    )
