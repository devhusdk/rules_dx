"""Pinned CUDA Toolkit components and the archs the pinned nvcc accepts."""

load("//core:platform_key.bzl", "platform_constraints", "platform_name")
load("//core/pins:dx_cuda.bzl", "DATA")

visibility(["//cc/private", "//core/...", "//cuda/..."])

CUDA_REDIST_VERSION = DATA["version"]

CUDA_VERSION = CUDA_REDIST_VERSION.rpartition(".")[0]

RULES_CUDA_VERSION = DATA["archives"]["rules_cuda"]["version"]

CUDA_PLATFORMS = {key: platform_name(key, "cuda") for key in ["linux_x86_64", "linux_arm64", "windows_x86_64", "windows_arm64"]}

_PINS = DATA

def _components(cell):
    return {
        name: struct(
            version = pin["version"],
            url = pin["urls"][0],
            sha256 = pin["sha256"],
            strip_prefix = pin["strip_prefix"],
        )
        for name, pin in _PINS["cells"][cell]["components"].items()
    }

CUDA_CELLS = {
    "linux_x86_64": struct(
        rules_cuda_platform = CUDA_PLATFORMS["linux_x86_64"],
        blocker = "",
        redist = CUDA_VERSION,
        exec_compatible_with = platform_constraints("linux_x86_64"),
        components = _components("linux_x86_64"),
    ),
    "linux_arm64": struct(
        rules_cuda_platform = CUDA_PLATFORMS["linux_arm64"],
        blocker = "",
        redist = CUDA_VERSION,
        exec_compatible_with = platform_constraints("linux_arm64"),
        components = _components("linux_arm64"),
    ),
    "windows_x86_64": struct(
        rules_cuda_platform = CUDA_PLATFORMS["windows_x86_64"],
        blocker = "",
        redist = CUDA_VERSION,
        exec_compatible_with = platform_constraints("windows_x86_64"),
        components = _components("windows_x86_64"),
    ),
    "windows_arm64": struct(
        rules_cuda_platform = CUDA_PLATFORMS["windows_arm64"],
        blocker = "",
        redist = CUDA_VERSION,
        exec_compatible_with = platform_constraints("windows_arm64"),
        components = _components("windows_arm64"),
    ),
}

def cuda_qualified_cells():
    return [cell for cell, pin in CUDA_CELLS.items() if not pin.blocker]

CUDA_ARCHS = [
    "compute_75",
    "compute_80",
    "compute_86",
    "compute_87",
    "compute_89",
    "compute_90",
    "compute_100",
    "compute_103",
    "compute_120",
    "compute_121",
    "sm_75",
    "sm_80",
    "sm_86",
    "sm_87",
    "sm_89",
    "sm_90",
    "sm_100",
    "sm_103",
    "sm_120",
    "sm_121",
]
