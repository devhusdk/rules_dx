"""Tests which pins count as Linux archives."""

load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load(":archives.bzl", "linux_archives")

visibility("private")

def _pin(sha256, url):
    return {"sha256": sha256, "urls": ["https://example.com/" + url, "https://mirror.example.com/" + url]}

def _checks():
    tables = [
        {
            "flat_linux_arm64": _pin("a", "flat"),
            "flat_windows_x86_64": _pin("b", "flat.zip"),
            "source": _pin("c", "source.tar.gz"),
        },
        {
            "tool": {
                "archives": {"one": _pin("d", "one-linux-musl.tar.gz"), "two": _pin("e", "two-aarch64.AppImage")},
                "cells": {
                    "linux_x86_64": {"components": {"lib": _pin("f", "lib.tar.xz")}, "extras": [_pin("g", "extra.tar.xz")]},
                    "macos_arm64": _pin("h", "tool.tar.xz"),
                },
                "version": "1.0",
            },
            "dx_android": {"archives": {"sdk-linux.zip": {"sha256": "i"}}},
            "dx_elixir": {"hex": {"linux_only": {"sha256": "j"}}},
        },
    ]
    return [
        expect_equal("Linux pins", {digest: pin["name"] for digest, pin in linux_archives(tables).items()}, {
            "a": "flat_linux_arm64",
            "e": "tool/archives/two",
            "f": "tool/cells/linux_x86_64/components/lib",
            "g": "tool/cells/linux_x86_64/extras/0",
            "i": "dx_android/archives/sdk-linux.zip",
        }),
        expect_equal("first URL", linux_archives(tables)["a"]["url"], "https://example.com/flat"),
    ]

archives_tests = load_tests(_checks)
