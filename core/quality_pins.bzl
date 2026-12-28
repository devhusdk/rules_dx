"""Versions of the pinned quality tools that code outside //core reads."""

load("@dx_pins_data//:quality_pins_data.bzl", "quality_data")

visibility(["//cli/update/...", "//ocaml/tests/...", "//tools/docs/ocaml/..."])

def _versions():
    pins = quality_data()["dx_quality_pins"]
    zanuda = pins["sources"]["zanuda"]
    return pins["tools"]["uv"]["version"], pins["sources"]["odoc"]["version"], zanuda["version"], zanuda["ocaml_ranges"]

UV_VERSION, ODOC_VERSION, ZANUDA_VERSION, ZANUDA_OCAML_RANGES = _versions()
