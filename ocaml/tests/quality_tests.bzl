"""Pin tests for the OCaml source-built tools."""

load("//core:pins.bzl", "is_sha256")
load("//core:quality_pins.bzl", "ZANUDA_OCAML_RANGES", "ZANUDA_VERSION")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "load_tests")
load("//ocaml/private/quality:duniverse.bzl", "PACKAGES", "PATCHES")
load("//ocaml/private/quality:repos.bzl", "patch_package")
load("//ocaml/private/toolchain:pins.bzl", "OCAML_VERSION")

visibility("private")

def _version(text):
    return tuple([int(part) for part in text.split(".")])

def in_ranges(version, ranges):
    """Returns whether version lies in one of the [lo, hi) ranges."""
    return any([_version(lo) <= _version(version) and _version(version) < _version(hi) for lo, hi in ranges])

def _checks():
    packages = PACKAGES
    dirs = [p["dir"] for p in packages]
    return [
        expect_true("zanuda accepts the pinned OCaml toolchain", in_ranges(OCAML_VERSION, ZANUDA_OCAML_RANGES)),
        expect_true("zanuda rejects OCaml 5.6", not in_ranges("5.6.0", ZANUDA_OCAML_RANGES)),
        expect_equal("zanuda version", [p["version"] for p in packages if p["name"] == "zanuda"], [ZANUDA_VERSION]),
        expect_equal("directories are unique", len(dirs), len(depset(dirs).to_list())),
        expect_true("archive count stays below the abort threshold", len(packages) <= 40),
        expect_equal("archives have a hex sha256", [p["name"] for p in packages if not is_sha256(p["sha256"])], []),
        expect_equal("archives come over https and name their version", [p["name"] for p in packages if not p["url"].startswith("https://") or p["version"] not in p["url"]], []),
        expect_equal("patch names map to directories", patch_package("zanuda.1-no-plugins.patch"), "zanuda"),
        expect_true("dune keeps its library directory", "dune_src" in dirs),
        expect_true("patches name packages", all([patch_package(p.split("/")[-1]) in dirs for p in PATCHES])),
    ]

ocaml_tools_tests = load_tests(_checks)
