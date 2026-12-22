"""Tests which pins count as Linux archives."""

load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load(":archives.bzl", "linux_archives")

visibility("private")

def _pin(sha256, url):
    return {"sha256": sha256, "urls": ["https://example.com/" + url, "https://mirror.example.com/" + url]}

_TABLES = [
    {
        "flat_linux_arm64": _pin("a", "flat") | {"dropped": ["bin/gui"]},
        "flat_windows_x86_64": _pin("b", "flat.zip"),
        "source": _pin("c", "source.tar.gz"),
    },
    {
        "dx_android": {"archives": {"sdk-linux.zip": {"sha256": "i"}}},
        "dx_elixir": {"hex": {"jason": {"sha256": "j"}}},
        "dx_sorbet": {"portable_ruby": {
            "sha256": {
                "make-x86_64.pkg.tar.zst": "k",
                "ruby.arm64_darwin.tar.gz": "l",
                "ruby.arm64_linux.tar.gz": "m",
            },
            "version": "1.2.3",
        }},
        "dx_tool_toolchains": {
            "archives": {"linux_aarch64_to_x86_64": _pin("d", "cross-x86_64.tar.xz"), "one": _pin("e", "one-linux-musl.tar.gz")},
            "cells": {
                "linux_x86_64": {"components": {"lib": _pin("f", "lib.tar.xz") | {"floor": "2.39"}}, "extras": [_pin("g", "extra.tar.xz") | {"dropped": ["html"], "strip_prefix": "extra-1.0"}]},
                "macos_arm64": _pin("h", "tool.tar.xz"),
            },
            "version": "1.0",
        },
    },
]

def _checks():
    linux = linux_archives(_TABLES)
    by_sha256 = linux.archives
    return [
        expect_equal("Linux pins", {digest: (pin["name"], pin["tools"], pin["platform"]) for digest, pin in by_sha256.items()}, {
            "a": ("flat_linux_arm64", ["flat"], "linux_arm64"),
            "d": ("dx_tool_toolchains/archives/linux_aarch64_to_x86_64", ["tool"], "linux_arm64"),
            "f": ("dx_tool_toolchains/cells/linux_x86_64/components/lib", ["tool"], "linux_x86_64"),
            "g": ("dx_tool_toolchains/cells/linux_x86_64/extras/0", ["tool"], "linux_x86_64"),
            "i": ("dx_android/archives/sdk-linux.zip", ["android"], "linux_x86_64"),
            "m": ("dx_sorbet/portable_ruby/ruby.arm64_linux.tar.gz", ["ruby"], "linux_arm64"),
        }),
        expect_equal("first URL", by_sha256["a"]["url"], "https://example.com/flat"),
        expect_equal("release URL", by_sha256["m"]["url"].split("/")[-2:], ["1.2.3-1", "ruby.arm64_linux.tar.gz"]),
        expect_equal("own floors", {digest: pin["floor"] for digest, pin in by_sha256.items() if "floor" in pin}, {"f": "2.39"}),
        expect_equal("dropped paths", {digest: pin["dropped"] for digest, pin in by_sha256.items() if "dropped" in pin}, {"a": ["bin/gui"], "g": ["extra-1.0/html"]}),
        expect_equal("every Linux pin has a URL", linux.without_url, []),
        expect_equal("Linux pin without a URL", linux_archives([{"tool": {"linux_arm64": {"sha256": "n"}}}]).without_url, ["tool/linux_arm64"]),
    ]

archives_tests = load_tests(_checks)
