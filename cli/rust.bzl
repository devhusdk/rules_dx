"""Rust macros for the crates in //cli, which Clippy checks with //cli:clippy.toml."""

load("//rust:defs.bzl", _rust_binary = "rust_binary", _rust_library = "rust_library")

visibility("//cli/...")

_CLIPPY_CONFIG = Label("//cli:clippy.toml")

def rust_binary(name, compile_data = None, **kwargs):
    """Declares a rust_binary that Clippy checks with //cli:clippy.toml."""
    _rust_binary(name = name, compile_data = (compile_data or []) + [_CLIPPY_CONFIG], **kwargs)

def rust_library(name, compile_data = None, **kwargs):
    """Declares a rust_library that Clippy checks with //cli:clippy.toml."""
    _rust_library(name = name, compile_data = (compile_data or []) + [_CLIPPY_CONFIG], **kwargs)
