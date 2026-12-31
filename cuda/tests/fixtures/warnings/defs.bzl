"""Checks that an nvcc and a host compiler warning fail the build, and that copts and cuda_copts turn each one off."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cuda:defs.bzl", "cuda_library", "cuda_test")
load("//cuda/private:defs.bzl", "CUDA_COMPATIBLE_WITH")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_ARCHS = ["sm_89"]
_TAGS = ["manual", "negative-fixture", "no-lint"]

def cuda_warning_test(name, src, warning, copts, target_compatible_with = []):
    """Compiles src as it is, with copts in a cuda_library and with cuda_copts in a cuda_test."""
    compatible = CUDA_COMPATIBLE_WITH + target_compatible_with
    cuda_library(name = name + "_strict", srcs = [src], gpu_archs = _ARCHS, tags = _TAGS + ["no-typecheck"])
    cuda_library(name = name + "_library", srcs = [src], copts = copts, gpu_archs = _ARCHS, tags = _TAGS)
    cuda_test(name = name + "_unit", size = "small", srcs = [src, "main.cc"], cuda_copts = copts, gpu_archs = _ARCHS, tags = _TAGS)
    compile_failures_test(
        name = name + "_strict_test",
        cases = {":" + name + "_strict": ("CudaCompile", warning)},
        target_compatible_with = compatible,
    )
    build_test(
        name = name + "_relaxed_test",
        size = "small",
        target_compatible_with = compatible,
        targets = [":" + name + "_library", ":" + name + "_unit"],
    )
