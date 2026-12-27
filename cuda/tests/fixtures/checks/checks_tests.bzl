"""Tests that every public CUDA macro declares check targets that run the tools of its sources."""

load("//core/testing:check_targets.bzl", "check_results_tests", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//cuda:defs.bzl", "cuda_binary", "cuda_library", "cuda_objects", "cuda_test")

visibility(["//cuda/tests/fixtures/checks"])

_ARCHS = ["sm_89"]
_SHARDS = {"format": ["cc"], "lint": ["cc", "text"], "typecheck": ["cc"]}

def cuda_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    cuda_library(name = library, srcs = ["fill.cu"], hdrs = ["fill.h"], gpu_archs = _ARCHS)
    cuda_library(name = name + "_old_os", srcs = ["fill.cu"], hdrs = ["fill.h"], gpu_archs = _ARCHS, min_os = {"macos": "15.0"})
    cuda_objects(name = name + "_objects", srcs = ["fill.cu"], hdrs = ["fill.h"], gpu_archs = _ARCHS)
    cuda_binary(name = name + "_binary", srcs = ["fill.cu", "main.cc"], hdrs = ["fill.h"], gpu_archs = _ARCHS)
    cuda_binary(name = name + "_no_lint", srcs = ["fill.cu", "main.cc"], hdrs = ["fill.h"], gpu_archs = _ARCHS, tags = ["negative-fixture", "no-lint"])
    cuda_test(name = name + "_unit", srcs = ["fill.cu", "main.cc"], hdrs = ["fill.h"], gpu_archs = _ARCHS)
    cuda_test(name = name + "_gpu", srcs = ["fill.cu", "fill_gpu.cu"], hdrs = ["fill.h"], gpu_archs = _ARCHS, min_compute_capability = "8.9", min_driver = "13.0")

    tests = []
    for owner, target in [
        (library, library),
        (name + "_old_os", name + "_old_os_min_os"),
        (name + "_objects", name + "_objects"),
        (name + "_binary", name + "_binary"),
        (name + "_binary_cuda", name + "_binary_cuda"),
        (name + "_unit", name + "_unit"),
        (name + "_unit_cuda", name + "_unit_cuda"),
        (name + "_gpu", name + "_gpu"),
        (name + "_gpu_cuda", name + "_gpu_cuda"),
    ]:
        tests += check_results_tests(name = owner, families = _SHARDS, target = target)
    tests += check_tools_tests(name = library, owner = library, only_classes = ["c", "cpp", "cuda"])
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal(
                "no-lint turns off the lint of the host and of the device sources",
                [declared_check_kinds(name + "_no_lint" + part) for part in ["", "_cuda"]],
                [["format", "typecheck"]] * 2,
            ),
            expect_equal("the private upstream has no check targets", declared_check_kinds(name + "_binary_upstream"), []),
            expect_equal(
                "the checks of the device sources are found by the public name",
                [
                    "dx-public-" + name + public in native.existing_rule(name + public + "_cuda.lint")["tags"]
                    for public in ["_binary", "_unit", "_gpu"]
                ],
                [True] * 3,
            ),
        ],
    )
    native.test_suite(name = name, tests = tests)
