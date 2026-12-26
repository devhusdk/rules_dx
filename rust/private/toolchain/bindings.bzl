"""Authoritative Rust toolchain bindings for quality adapters."""

load("@rules_rust//rust:clippy_toolchain.bzl", "find_clippy")

visibility(["//core/quality/testdata", "//rust/private", "//rust/private/quality", "//rust/tests", "//rust/tests/fixtures/consumer_wasm"])

RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
CLIPPY_TOOLCHAIN_TYPE = "@rules_rust//rust/clippy:toolchain_type"
RUSTFMT_TOOLCHAIN_TYPE = "@rules_rust//rust/rustfmt:toolchain_type"

RUST_TOOLCHAIN_FILES = ["clippy_driver", "rustc", "rustfmt"]

_TOOL_TOOLCHAIN_TYPES = {
    "clippy_driver": CLIPPY_TOOLCHAIN_TYPE,
    "rustfmt": RUSTFMT_TOOLCHAIN_TYPE,
}

def _resolved(ctx, toolchain_type):
    toolchain = ctx.toolchains[toolchain_type]
    if toolchain == None:
        fail("{}: no {} resolves for the target platform".format(ctx.label, toolchain_type))
    return toolchain

def _clippy(ctx, rust):
    clippy = find_clippy(ctx, rust)
    if clippy == None:
        fail("{}: neither {} nor the Rust toolchain provides clippy-driver".format(ctx.label, CLIPPY_TOOLCHAIN_TYPE))
    return clippy

def rust_toolchain_file(ctx, tool):
    """Return the clippy_driver, rustc or rustfmt File of the selected toolchains."""
    if tool == "rustfmt":
        return _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE).rustfmt
    rust = _resolved(ctx, RUST_TOOLCHAIN_TYPE)
    return rust.rustc if tool == "rustc" else _clippy(ctx, rust).clippy_driver

def rust_toolchain_toolchains(tools, mandatory = True):
    """Toolchain requirements an adapter rule must declare to read tools; only a rule that names a tool fetches it."""
    return [config_common.toolchain_type(RUST_TOOLCHAIN_TYPE, mandatory = mandatory)] + [
        config_common.toolchain_type(_TOOL_TOOLCHAIN_TYPES[tool], mandatory = mandatory)
        for tool in tools
        if tool != "rustc"
    ]

def rust_toolchain_runtime_files(ctx, tool):
    """Return a depset of the files the selected toolchains' clippy_driver, rustc or rustfmt loads at run time; rustfmt needs no sysroot."""
    if tool == "rustfmt":
        return _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE).rustc_lib
    rust = _resolved(ctx, RUST_TOOLCHAIN_TYPE)
    return rust.rustc_lib if tool == "rustc" else _clippy(ctx, rust).all_files
