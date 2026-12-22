"""Unit tests for the release matrix."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":matrix.bzl", "RELEASE_MATRIX", "release_cell_archive", "release_cell_symbols", "release_matrix_cell", "release_matrix_json")

visibility("private")

def _field(field):
    """Returns one field of every cell in matrix order."""
    return [cell[field] for cell in RELEASE_MATRIX]

def matrix_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "matrix names pin the six-cell order",
                _field("name"),
                ["dx-linux-x86_64", "dx-linux-arm64", "dx-macos-arm64", "dx-macos-x86_64", "dx-windows-x86_64", "dx-windows-arm64"],
            ),
            expect_equal(
                "matrix formats are tar.gz on unix and zip on windows",
                _field("format"),
                ["tar.gz", "tar.gz", "tar.gz", "tar.gz", "zip", "zip"],
            ),
            expect_equal(
                "matrix exes carry .exe on windows only",
                _field("exe"),
                ["dx", "dx", "dx", "dx", "dx.exe", "dx.exe"],
            ),
            expect_equal(
                "matrix maps arm64 to the aarch64 machine",
                _field("machine"),
                ["x86_64", "aarch64", "aarch64", "x86_64", "x86_64", "aarch64"],
            ),
            expect_equal(
                "matrix constraints pin os and cpu",
                release_matrix_cell("dx-macos-arm64")["constraints"],
                ["@platforms//os:osx", "@platforms//cpu:aarch64"],
            ),
            expect_equal(
                "matrix archive names follow the cell format",
                [release_cell_archive(cell) for cell in RELEASE_MATRIX],
                ["dx-linux-x86_64.tar.gz", "dx-linux-arm64.tar.gz", "dx-macos-arm64.tar.gz", "dx-macos-x86_64.tar.gz", "dx-windows-x86_64.zip", "dx-windows-arm64.zip"],
            ),
            expect_equal(
                "matrix ships a symbols zip for windows cells only",
                [release_cell_symbols(cell) for cell in RELEASE_MATRIX],
                [None, None, None, None, "dx-windows-x86_64-pdb.zip", "dx-windows-arm64-pdb.zip"],
            ),
            expect_equal(
                "matrix unknown name has no cell",
                release_matrix_cell("dx-plan9-mips"),
                None,
            ),
            expect_equal(
                "matrix json carries the schema and every cell in matrix order",
                [json.decode(release_matrix_json())["schema"], [c["name"] for c in json.decode(release_matrix_json())["cells"]]],
                ["release-matrix/v1", _field("name")],
            ),
        ],
    )
