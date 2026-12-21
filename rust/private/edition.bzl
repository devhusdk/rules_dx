"""Rust edition for every crate target, from //core/modules:versions.bzl."""

load("//core/modules:versions.bzl", _RUST_EDITION = "RUST_EDITION")

visibility(["//android/private/library", "//rust/private/quality"])

RUST_EDITION = _RUST_EDITION
