"""Public Rust module extensions."""

load("@rules_rs//rs:extensions.bzl", _crate = "crate")
load("//rust/private/toolchain:extension.bzl", _rust = "rust")

cargo = _crate
rust = _rust
