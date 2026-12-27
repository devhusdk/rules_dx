"""Unit checks for the search lines the ty context hook writes from a target's transitive sources."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//python/private/quality:python.bzl", "ty_search_lines")

visibility("private")

_BIN = "bazel-out/k8-fastbuild/bin"

def _generated(path):
    dirname = path.rpartition("/")[0]
    return struct(is_directory = False, is_source = False, path = path, dirname = dirname, root = struct(path = _BIN))

def _tree(path, short_path):
    return struct(is_directory = True, is_source = False, path = path, short_path = short_path, dirname = path.rpartition("/")[0], root = struct(path = _BIN))

def ty_search_unit_tests(name):
    """Instantiates the ty search line checks."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "a main repository source file offers each package above it, keyed by import",
                ty_search_lines(struct(is_directory = False, is_source = True, path = "pkg/src/a.py", dirname = "pkg/src", root = struct(path = "")), "_main"),
                [
                    "_main/pkg\tpkg",
                    "_main/pkg/src\tpkg/src",
                ],
            ),
            expect_equal(
                "a source file at the main repository root offers nothing",
                ty_search_lines(struct(is_directory = False, is_source = True, path = "a.py", dirname = "", root = struct(path = "")), "_main"),
                [],
            ),
            expect_equal(
                "an external repository source file offers its repository root under external and each package above it",
                ty_search_lines(struct(is_directory = False, is_source = True, path = "external/ext+/pkg/a.py", dirname = "external/ext+/pkg", root = struct(path = "")), "_main"),
                [
                    "ext+\texternal/ext+",
                    "ext+/pkg\texternal/ext+/pkg",
                ],
            ),
            expect_equal(
                "an installed wheel tree is searched itself",
                ty_search_lines(_tree("bazel-out/k8-fastbuild/bin/external/pypi+/click.install", "../pypi+/click.install"), "_main"),
                "bazel-out/k8-fastbuild/bin/external/pypi+/click.install",
            ),
            expect_equal(
                "any other tree is searched from its directory",
                ty_search_lines(_tree("bazel-out/k8-fastbuild/bin/pkg/gen_tree", "pkg/gen_tree"), "_main"),
                "bazel-out/k8-fastbuild/bin/pkg",
            ),
            expect_equal(
                "a main repository generated file offers the output root and each package above it, keyed by import",
                ty_search_lines(_generated(_BIN + "/pkg/src/api_pb2.py"), "_main"),
                [
                    "_main\t" + _BIN,
                    "_main/pkg\t" + _BIN + "/pkg",
                    "_main/pkg/src\t" + _BIN + "/pkg/src",
                ],
            ),
            expect_equal(
                "a generated file at the output root offers only the main repository root",
                ty_search_lines(_generated(_BIN + "/top_pb2.py"), "_main"),
                ["_main\t" + _BIN],
            ),
            expect_equal(
                "a main repository generated file is keyed by the workspace name it is given",
                ty_search_lines(_generated(_BIN + "/pkg/gen.py"), "my_ws"),
                [
                    "my_ws\t" + _BIN,
                    "my_ws/pkg\t" + _BIN + "/pkg",
                ],
            ),
            expect_equal(
                "an external repository generated file offers its repository root under external and each package above it",
                ty_search_lines(_generated(_BIN + "/external/ext+/pkg/gen.py"), "_main"),
                [
                    "ext+\t" + _BIN + "/external/ext+",
                    "ext+/pkg\t" + _BIN + "/external/ext+/pkg",
                ],
            ),
        ],
    )
