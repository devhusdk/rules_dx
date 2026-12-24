"""Analysis-time checks for dx CUDA targets."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/modules:cuda.bzl", "CUDA_ARCHS", "CUDA_CELLS", "cuda_qualified_cells")
load("//core/modules:versions.bzl", "CUDA_REDIST_VERSION", "CUDA_VERSION")

visibility(["//cuda/private", "//cuda/private/gpu", "//cuda/tests"])

def arch_errors(archs):
    """Returns one error per arch spec token that the pinned nvcc does not support."""
    if not archs:
        return ["dx_cuda: gpu_archs is empty; set gpu_archs, for example gpu_archs = [\"sm_89\"]"]
    errors = []
    for spec in archs:
        for part in spec.replace(":", ",").split(","):
            token = part.strip()
            if token not in CUDA_ARCHS:
                errors.append("dx_cuda: arch '" + token + "' is not supported by nvcc " + CUDA_VERSION + "; supported: " + ", ".join(CUDA_ARCHS))
    return errors

def _version(text):
    parts = text.split(".") if type(text) == "string" else []
    if len(parts) != 2 or not parts[0].isdigit() or not parts[1].isdigit():
        return None
    return (int(parts[0]), int(parts[1]))

def _lowest_arch(archs):
    lowest = None
    for spec in archs or []:
        for part in spec.replace(":", ",").split(","):
            token = part.strip()
            for prefix in ("sm_", "compute_"):
                number = token[len(prefix):]
                if token.startswith(prefix) and number.isdigit():
                    cc = (int(number) // 10, int(number) % 10)
                    if lowest == None or cc < lowest:
                        lowest = cc
    return lowest

def gpu_requirement_errors(archs, min_compute_capability, min_driver):
    """Returns errors for GPU test requirements that the archs or the pinned toolkit cannot meet."""
    errors = []
    cc = _version(min_compute_capability)
    lowest = _lowest_arch(archs)
    if cc == None:
        errors.append("dx_cuda: min_compute_capability '" + str(min_compute_capability) + "' is not X.Y, for example \"8.9\"")
    elif lowest != None and cc < lowest:
        errors.append("dx_cuda: min_compute_capability " + min_compute_capability + " is below the lowest arch in gpu_archs (%d.%d)" % lowest)
    driver = _version(min_driver)
    pinned = _version(CUDA_VERSION)
    floor = "%d.0" % pinned[0]
    if driver == None:
        errors.append("dx_cuda: min_driver '" + str(min_driver) + "' is not X.Y, for example \"" + floor + "\"")
    elif driver < (pinned[0], 0) or driver > pinned:
        errors.append("dx_cuda: min_driver " + min_driver + " is outside " + floor + " to " + CUDA_VERSION + " for the pinned toolkit")
    return errors

def _gpu_check_impl(ctx):
    errors = gpu_requirement_errors(ctx.attr.archs, ctx.attr.min_compute_capability, ctx.attr.min_driver)
    if errors:
        fail("\n".join(errors))
    return [DefaultInfo()]

cuda_gpu_check = rule(
    implementation = _gpu_check_impl,
    doc = "Fails analysis when a dx CUDA GPU test declares requirements its archs or the pinned toolkit cannot meet.",
    attrs = {
        "archs": attr.string_list(doc = "Arch specs of the checked test."),
        "min_compute_capability": attr.string(doc = "Lowest device compute capability, as X.Y."),
        "min_driver": attr.string(doc = "Lowest CUDA driver version, as X.Y."),
    },
)

def gpu_device_errors(compute_capability, driver):
    """Returns errors for a declared GPU device that is half set or not X.Y."""
    if compute_capability == "" and driver == "":
        return []
    errors = []
    if _version(compute_capability) == None:
        errors.append("dx_cuda: --@rules_dx//cuda:gpu_compute_capability '" + compute_capability + "' is not X.Y, for example 8.9")
    if _version(driver) == None:
        errors.append("dx_cuda: --@rules_dx//cuda:gpu_driver '" + driver + "' is not X.Y, for example " + CUDA_VERSION)
    return errors

def gpu_device_source(compute_capability, driver):
    """Returns the C++ source that holds the declared GPU device."""
    return "\n".join([
        "#include \"cuda/private/gpu/gpu_device.h\"",
        "",
        "const char *dx_gpu_device_compute_capability(void) { return \"" + compute_capability + "\"; }",
        "",
        "const char *dx_gpu_device_driver(void) { return \"" + driver + "\"; }",
        "",
    ])

def _gpu_device_impl(ctx):
    compute_capability = ctx.attr.compute_capability[BuildSettingInfo].value
    driver = ctx.attr.driver[BuildSettingInfo].value
    errors = gpu_device_errors(compute_capability, driver)
    if errors:
        fail("\n".join(errors))
    out = ctx.actions.declare_file(ctx.label.name + ".cc")
    ctx.actions.write(out, gpu_device_source(compute_capability, driver))
    return [DefaultInfo(files = depset([out]))]

cuda_gpu_device = rule(
    implementation = _gpu_device_impl,
    doc = "Writes the declared GPU device as a C++ source and fails analysis when it is half set or not X.Y.",
    attrs = {
        "compute_capability": attr.label(
            doc = "Flag that holds the compute capability of the GPU, as X.Y.",
            default = "//cuda:gpu_compute_capability",
            providers = [BuildSettingInfo],
        ),
        "driver": attr.label(
            doc = "Flag that holds the CUDA driver version of the machine, as X.Y.",
            default = "//cuda:gpu_driver",
            providers = [BuildSettingInfo],
        ),
    },
)

def compiler_errors(compiler):
    """Returns an error when rules_cuda is set to a compiler other than nvcc."""
    if compiler != "nvcc":
        return ["dx_cuda: @rules_cuda//cuda:compiler is '" + compiler + "'; dx CUDA targets compile with nvcc only"]
    return []

def component_markers(name):
    """Returns the repo suffixes rules_cuda gives a pinned component, one per qualified platform."""
    version = CUDA_REDIST_VERSION.replace(".", "_")
    return [
        "+cuda_" + name + "_" + CUDA_CELLS[cell].rules_cuda_platform.replace("-", "_") + "_" + version + "/"
        for cell in cuda_qualified_cells()
    ]

def in_component(path, name):
    """Returns whether path is a file of the pinned component."""
    return any([marker in path for marker in component_markers(name)])

def toolkit_errors(nvcc_path, toolkit_path, version):
    """Returns errors for a CUDA toolchain that is not the pinned nvcc toolkit."""
    if toolkit_path.startswith("/") or not in_component(nvcc_path, "nvcc"):
        return ["dx_cuda: the CUDA toolkit is not the pinned redistributable (nvcc at '" + nvcc_path + "'); remove your own rules_cuda cuda.redist_json and cuda.toolkit tags"]
    if version != CUDA_VERSION:
        return ["dx_cuda: the CUDA toolkit is " + version + "; dx CUDA targets need " + CUDA_VERSION]
    return []

def component_errors(name, paths):
    """Returns errors for a library component whose files are not from the pinned redistributable."""
    if not paths:
        return ["dx_cuda: component '" + name + "' has no files; remove your own rules_cuda cuda.redist_json tag"]
    for path in paths:
        if not in_component(path, name):
            return ["dx_cuda: component '" + name + "' is not the pinned redistributable (file '" + path + "'); remove your own rules_cuda cuda.redist_json and cuda.toolkit tags"]
    return []

_BANNED_COPTS = ["-w", "--disable-warnings", "--expt-relaxed-constexpr", "-expt-relaxed-constexpr", "--use_fast_math", "-use_fast_math", "/w", "/W0", "-W0"]
_BANNED_COPT_PREFIXES = ["-Wno-", "--diag-suppress", "-diag-suppress", "--diag_suppress", "-diag_suppress", "/wd", "-wd"]
_PASSTHROUGH_COPTS = ["-Xcompiler", "--compiler-options", "-Xcudafe", "-Xptxas", "--ptxas-options"]

def _banned_flag(flag):
    return flag in _BANNED_COPTS or any([flag.startswith(prefix) for prefix in _BANNED_COPT_PREFIXES])

def _banned_payload(payload):
    return any([_banned_flag(part) for part in payload.replace(" ", ",").replace("\t", ",").split(",")])

def _banned_copt(flag, passthrough):
    """Returns whether one copt, or a flag it passes on to the host compiler, cudafe or ptxas, is banned."""
    if passthrough:
        return _banned_payload(flag)
    for prefix in _PASSTHROUGH_COPTS:
        if flag.startswith(prefix + "="):
            return _banned_payload(flag[len(prefix) + 1:])
    return _banned_flag(flag)

def copt_errors(copts, host_copts = []):
    """Returns one error per nvcc copt or host copt that silences warnings or relaxes device-code checks."""
    banned = []
    passthrough = False
    for flag in copts:
        if _banned_copt(flag, passthrough):
            banned.append(flag)
        passthrough = flag in _PASSTHROUGH_COPTS
    banned.extend([flag for flag in host_copts if _banned_payload(flag)])
    return ["dx_cuda: copt '" + flag + "' silences warnings or relaxes device code; fix the code instead" for flag in banned]

def _check_impl(ctx):
    errors = compiler_errors(ctx.attr._compiler[BuildSettingInfo].value) + arch_errors(ctx.attr.archs) + copt_errors(ctx.attr.copts, ctx.attr.host_copts)
    if errors:
        fail("\n".join(errors))
    return [DefaultInfo()]

cuda_check = rule(
    implementation = _check_impl,
    doc = "Fails analysis when a dx CUDA target uses an unsupported arch, compiler or copt.",
    attrs = {
        "archs": attr.string_list(doc = "Arch specs of the checked target."),
        "copts": attr.string_list(doc = "nvcc copts of the checked target."),
        "host_copts": attr.string_list(doc = "Host compiler copts of the checked target."),
        "_compiler": attr.label(default = "@rules_cuda//cuda:compiler"),
    },
)
