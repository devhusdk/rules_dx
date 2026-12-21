"""Versions of the pinned quality tools that code outside //core reads."""

load("//core/private:quality_pins_data.bzl", "QUALITY_DATA")

visibility(["//cli/update/...", "//ocaml/tests/...", "//tools/docs/ocaml/..."])

_SOURCES = QUALITY_DATA["dx_quality_pins"]["sources"]

UV_VERSION = QUALITY_DATA["dx_quality_pins"]["tools"]["uv"]["version"]
ODOC_VERSION = _SOURCES["odoc"]["version"]
ZANUDA_VERSION = _SOURCES["zanuda"]["version"]
ZANUDA_OCAML_RANGES = _SOURCES["zanuda"]["ocaml_ranges"]
