"""Tests of the collection of pinned source files."""

load("//cli/prebuilt:source_pins.bzl", "source_pins")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//deploy/private/release:inventory_texts.bzl", "inventory_text_pins")
load("//tools/bazelisk:release.bzl", "bazel_source_pins")

visibility("private")

_HOST = "https://raw.githubusercontent.com/o/r/v1/"

_LICENSE_TOML = """[[inventory]]
texts = [
  { url = "%sLICENSE", sha256 = "a" },
  { url = "%sNOTICE.md", sha256 = "b", redistributable = false },
  { url = "%sCOPYING", sha256 = "c", redistributable = true },
]
""" % (_HOST, _HOST, _HOST)

def source_files_tests(name):
    """Declares the test of source_pins.

    Args:
        name: Name of the test.
    """
    found, errors = source_pins({
        "archives": {
            "elsewhere": {"sha256": "a", "urls": ["https://a.test/LICENSE"]},
            "text": {"sha256": "b", "urls": [_HOST + "LICENSE"]},
            "text_mirror": {"sha256": "b", "urls": [_HOST.replace("v1", "v2") + "LICENSE"]},
            "withheld": {"redistributable": False, "sha256": "d", "urls": [_HOST + "terms.txt"]},
        },
        "cells": [{"linux": {"sha256": "c", "url": _HOST + "dir/tool.proto"}}],
        "unpinned": {"urls": [_HOST + "main.json"]},
    })
    texts, text_errors = inventory_text_pins(_LICENSE_TOML)
    starlark_test(name = name, mode = "unit", checks = [
        expect_equal("files on the source host that may be redistributed are found at any depth, by sha256 and file name, with every url", {path: sorted(urls) for path, urls in found.items()}, {
            "b/LICENSE": [_HOST + "LICENSE", _HOST.replace("v1", "v2") + "LICENSE"],
            "c/tool.proto": [_HOST + "dir/tool.proto"],
        }),
        expect_equal("a file on the source host without a sha256 is an error", errors, [_HOST + "main.json: set sha256"]),
        expect_equal("a text of license.toml that may not be redistributed is left out", (source_pins(texts), text_errors), (({
            "a/LICENSE": [_HOST + "LICENSE"],
            "c/COPYING": [_HOST + "COPYING"],
        }, []), [])),
        expect_equal("the files of a Bazel fork come from the release .bazelversion names", bazel_source_pins("o/2.0.0-x1\n", {"a/b.proto": {"sha256": "e"}}), {
            "a/b.proto": {"sha256": "e", "urls": ["https://raw.githubusercontent.com/o/bazel/2.0.0-x1/a/b.proto"]},
        }),
    ])
