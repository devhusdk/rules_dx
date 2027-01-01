"""Checks that an nvcc and a host compiler warning fail the build, and that copts and cuda_copts turn off each one and all."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cuda:defs.bzl", "cuda_library", "cuda_test")
load("//cuda/private:defs.bzl", "CUDA_COMPATIBLE_WITH")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_ARCHS = ["sm_89"]
_TAGS = ["manual", "negative-fixture", "no-lint"]

def cuda_warning_test(name, src, warning, copts = None, target_compatible_with = []):
    """Compiles src as it is, and with copts, if any, and with -w in the copts of a cuda_library and the cuda_copts of a cuda_test."""
    compatible = CUDA_COMPATIBLE_WITH + target_compatible_with
    cuda_library(name = name + "_strict", srcs = [src], gpu_archs = _ARCHS, tags = _TAGS + ["no-typecheck"])
    relaxed = []
    for suffix, flags in {"_one": copts, "_all": ["-w"]}.items():
        if not flags:
            continue
        cuda_library(name = name + suffix + "_library", srcs = [src], copts = flags, gpu_archs = _ARCHS, tags = _TAGS)
        cuda_test(name = name + suffix + "_unit", size = "small", srcs = [src, "main.cc"], cuda_copts = flags, gpu_archs = _ARCHS, tags = _TAGS)
        relaxed += [":" + name + suffix + "_library", ":" + name + suffix + "_unit"]
    compile_failures_test(
        name = name + "_strict_test",
        cases = {":" + name + "_strict": ("CudaCompile", warning)},
        target_compatible_with = compatible,
    )
    build_test(
        name = name + "_relaxed_test",
        size = "small",
        target_compatible_with = compatible,
        targets = relaxed,
    )
