"""Analysis tests for which platform, compiler and GPU settings accept CUDA targets."""

load("//core:cells.bzl", "unsupported")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")
load("//cuda/private:defs.bzl", "CUDA_COMPATIBLE_WITH", "GPU_DECLARED", "MSVC_LINK_ON_WINDOWS")

visibility("private")

_COMPILER = str(Label("//cc:compiler"))
_GPU = str(Label("//cuda:gpu_compute_capability"))
_RISCV = str(Label("//tools/platforms:linux_riscv64"))
_NO_WINDOWS_EXEC = {"//command_line_option:extra_execution_platforms": [_RISCV], "//command_line_option:host_platform": _RISCV}

def _make(platform, compiler, exec_settings = {}):
    return gate_test_rule({
        "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
        _COMPILER: compiler,
    } | exec_settings)

_windows_llvm_test = _make("windows_x86_64", "llvm", _NO_WINDOWS_EXEC)
_windows_msvc_test = _make("windows_x86_64", "msvc", _NO_WINDOWS_EXEC)
_windows_arm64_llvm_test = _make("windows_arm64", "llvm", _NO_WINDOWS_EXEC)
_windows_arm64_msvc_test = _make("windows_arm64", "msvc", _NO_WINDOWS_EXEC)
_windows_host_llvm_test = _make("windows_x86_64", "llvm")
_windows_host_msvc_test = _make("windows_x86_64", "msvc")
_linux_llvm_test = _make("linux_x86_64", "llvm")
_macos_llvm_test = _make("macos_arm64", "llvm")
_gpu_declared_test = gate_test_rule({_GPU: "12.0"})
_gpu_undeclared_test = gate_test_rule({_GPU: ""})

def cuda_cell_tests(name):
    """Checks CUDA_COMPATIBLE_WITH and MSVC_LINK_ON_WINDOWS per platform and compiler, and GPU_DECLARED with and without a declared GPU."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = CUDA_COMPATIBLE_WITH, tags = ["manual"])
    link_probe = name + "_link_probe"
    gate_probe(name = link_probe, gate = MSVC_LINK_ON_WINDOWS, tags = ["manual"])
    gpu_probe = name + "_gpu_probe"
    gate_probe(name = gpu_probe, gate = GPU_DECLARED, tags = ["manual"])
    _windows_llvm_test(name = name + "_windows_llvm", target_under_test = ":" + probe, expected = unsupported("cuda_windows"), size = "small")
    _windows_msvc_test(name = name + "_windows_msvc", target_under_test = ":" + probe, expected = unsupported("cuda_windows"), size = "small")
    _windows_arm64_llvm_test(name = name + "_windows_arm64_llvm", target_under_test = ":" + probe, expected = unsupported("cuda_windows"), size = "small")
    _windows_arm64_msvc_test(name = name + "_windows_arm64_msvc", target_under_test = ":" + probe, expected = unsupported("cuda_windows"), size = "small")
    _linux_llvm_test(name = name + "_linux_llvm", target_under_test = ":" + probe, expected = [], size = "small")
    _macos_llvm_test(name = name + "_macos_llvm", target_under_test = ":" + probe, expected = unsupported("cuda"), size = "small")
    _linux_llvm_test(name = name + "_link_linux_llvm", target_under_test = ":" + link_probe, expected = [], size = "small")
    _windows_llvm_test(name = name + "_link_windows_without_toolchain", target_under_test = ":" + link_probe, expected = [], size = "small")
    _windows_host_llvm_test(name = name + "_link_windows_host_llvm", target_under_test = ":" + link_probe, expected = unsupported("cuda_library_without_msvc"), size = "small", target_compatible_with = platform_constraints("windows_x86_64"))
    _windows_host_msvc_test(name = name + "_link_windows_host_msvc", target_under_test = ":" + link_probe, expected = [], size = "small", target_compatible_with = platform_constraints("windows_x86_64"))
    _gpu_declared_test(name = name + "_gpu_declared", target_under_test = ":" + gpu_probe, expected = [], size = "small")
    _gpu_undeclared_test(name = name + "_gpu_undeclared", target_under_test = ":" + gpu_probe, expected = unsupported("cuda_without_gpu"), size = "small")
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_llvm",
            ":" + name + "_windows_msvc",
            ":" + name + "_windows_arm64_llvm",
            ":" + name + "_windows_arm64_msvc",
            ":" + name + "_linux_llvm",
            ":" + name + "_macos_llvm",
            ":" + name + "_link_linux_llvm",
            ":" + name + "_link_windows_without_toolchain",
            ":" + name + "_link_windows_host_llvm",
            ":" + name + "_link_windows_host_msvc",
            ":" + name + "_gpu_declared",
            ":" + name + "_gpu_undeclared",
        ],
    )
