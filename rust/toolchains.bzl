"""The rules_dx Rust toolchain hubs, which load nothing from rules_rust."""

load("//rust/private/toolchain:hub.bzl", _dx_rust_toolchains = "dx_rust_toolchains")

rust_toolchains = _dx_rust_toolchains
