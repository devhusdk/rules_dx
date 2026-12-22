"""Pinned Erlang/OTP runtime and native closure identities."""

load("//core:jammy_runtime.bzl", "jammy_packages")
load("//core/pins:dx_erlang.bzl", "DATA")
load("//core/private:platform_constraints.bzl", "cell_constraints")

visibility(["//core/quality", "//core/tests", "//elixir/private", "//elixir/tests", "//elixir/tests/fixtures/runtime", "//erlang/private", "//erlang/private/tools", "//erlang/tests", "//erlang/tests/fixtures/runtime", "//tools/host_glibc"])

_PINS = DATA

_ARCHIVES = _PINS["archives"]

OTP_VERSION = _PINS["version"]

ERTS_VERSION = _PINS["erts_version"]

OTP_RELEASE = _PINS["otp_release"]

ELVIS_VERSION = _ARCHIVES["dx_elvis"]["version"]

ELVIS_CORE_VERSION = _ARCHIVES["dx_elvis_core"]["version"]

HEX_SOURCES = {
    name: struct(package = pin["package"], sha256 = pin["sha256"], version = pin["version"])
    for name, pin in _PINS["hex"].items()
}

_RUNTIME = ["libtinfo6", "zlib1g", "gcc-12-base", "libgcc-s1", "libstdc++6", "libssl3"]

def _cell(cell, constraints, runtime = []):
    pin = _PINS["cells"][cell]
    return struct(
        exec_compatible_with = cell_constraints(constraints),
        sha256 = pin["sha256"],
        urls = pin["urls"],
        strip_prefix = pin["strip_prefix"],
        runtime = runtime,
    )

CELLS = {
    "linux_x86_64": _cell("linux_x86_64", "linux_x86_64", jammy_packages("linux_x86_64", _RUNTIME)),
    "linux_arm64": _cell("linux_arm64", "linux_aarch64", jammy_packages("linux_arm64", _RUNTIME)),
    "macos_arm64": _cell("macos_arm64", "macos_aarch64"),
    "windows_x86_64": _cell("windows_x86_64", "windows_x86_64"),
    "windows_arm64": _cell("windows_arm64", "windows_aarch64"),
}

DIALYZER_PLT_CORE = ["erts", "kernel", "stdlib"]

DIALYZER_PLT_APPS = ["compiler", "crypto", "syntax_tools", "sasl", "public_key", "ssl", "inets", "tools", "runtime_tools", "eunit"]
