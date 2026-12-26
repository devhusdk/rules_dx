"""Tests of the collection of pinned source files."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":source_files.bzl", "source_pins")

visibility("private")

_HOST = "https://raw.githubusercontent.com/o/r/v1/"

def source_files_tests(name):
    """Declares the test of source_pins.

    Args:
        name: Name of the test.
    """
    found, errors = source_pins({
        "archives": {
            "elsewhere": {"sha256": "a", "urls": ["https://a.test/LICENSE"]},
            "text": {"sha256": "b", "urls": [_HOST + "LICENSE"]},
        },
        "cells": [{"linux": {"sha256": "c", "url": _HOST + "dir/tool.proto"}}],
        "unpinned": {"urls": [_HOST + "main.json"]},
    })
    starlark_test(name = name, mode = "unit", checks = [
        expect_equal("files on the source host are found at any depth, by sha256 and file name", {path: file.urls for path, file in found.items()}, {
            "b/LICENSE": [_HOST + "LICENSE"],
            "c/tool.proto": [_HOST + "dir/tool.proto"],
        }),
        expect_equal("a file on the source host without a sha256 is an error", errors, [_HOST + "main.json: set sha256"]),
    ])
