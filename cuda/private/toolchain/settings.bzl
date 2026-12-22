"""The cells dx CUDA targets build for."""

load("//core:platform_support.bzl", "lang_support")
load("//core/modules:cuda.bzl", "CUDA_CELLS")

visibility(["//cuda", "//cuda/private"])

PLATFORM_SUPPORT = lang_support("cuda", CUDA_CELLS)
