"""Public Rust module extensions."""

load("@rules_rs//rs:extensions.bzl", _crate = "crate")
load("@rules_rs//rs:rules_rust_reexported_extensions.bzl", _rust = "rust")

cargo = _crate
rust = _rust
