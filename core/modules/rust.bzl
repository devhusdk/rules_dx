"""Rust foundation pins plus crate manifests."""

load(":lock_registry.bzl", "LOCK_REGISTRY")
load(":versions.bzl", _RUST_VERSION = "RUST_VERSION")

visibility("private")

RUST_VERSION = _RUST_VERSION

CRATE_CARGO_LOCK = "//:" + LOCK_REGISTRY["cargo"]["lock"]
