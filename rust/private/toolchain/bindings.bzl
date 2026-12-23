"""Authoritative Rust toolchain bindings for quality adapters."""

load("@rules_rust//rust:clippy_toolchain.bzl", "find_clippy")

visibility(["//core/quality/testdata", "//rust/private", "//rust/private/quality", "//rust/tests", "//rust/tests/fixtures/consumer_wasm"])

RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
CLIPPY_TOOLCHAIN_TYPE = "@rules_rust//rust/clippy:toolchain_type"
RUSTFMT_TOOLCHAIN_TYPE = "@rules_rust//rust/rustfmt:toolchain_type"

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

def rust_toolchain_tools(ctx):
    """Return the (clippy_driver, rustfmt) Files for the selected toolchains."""
    clippy = _clippy(ctx, _resolved(ctx, RUST_TOOLCHAIN_TYPE))
    rustfmt = _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE)
    return clippy.clippy_driver, rustfmt.rustfmt

def rust_toolchain_rustc(ctx):
    """Return the rustc File for the selected toolchain."""
    return _resolved(ctx, RUST_TOOLCHAIN_TYPE).rustc

def rust_toolchain_toolchains(mandatory = True):
    """Toolchain requirements an adapter rule must declare for rust_toolchain_tools."""
    return [
        config_common.toolchain_type(RUST_TOOLCHAIN_TYPE, mandatory = mandatory),
        config_common.toolchain_type(CLIPPY_TOOLCHAIN_TYPE, mandatory = False),
        config_common.toolchain_type(RUSTFMT_TOOLCHAIN_TYPE, mandatory = mandatory),
    ]

def rust_toolchain_runtime_files(ctx, tool):
    """Return a depset of the files the selected toolchains' clippy_driver, rustc or rustfmt loads at run time; rustfmt needs no sysroot."""
    if tool == "rustfmt":
        return _resolved(ctx, RUSTFMT_TOOLCHAIN_TYPE).rustc_lib
    rust = _resolved(ctx, RUST_TOOLCHAIN_TYPE)
    return depset(transitive = [rust.rustc_lib, _clippy(ctx, rust).all_files])
