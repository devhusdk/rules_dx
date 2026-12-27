"""The components of rules_dx's own Rust toolchain extension, for the toolchain targets of rules_rs."""

load("@rust_toolchain_labels//:defs.bzl", _rust_toolchain_component_label = "rust_toolchain_component_label")

visibility("@rules_rs//rs/toolchains")

rust_toolchain_component_label = _rust_toolchain_component_label
