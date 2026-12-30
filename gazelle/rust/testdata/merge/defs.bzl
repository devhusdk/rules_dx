"""Macros that wrap rust_test."""

load("@rules_dx//rust:defs.bzl", "rust_test")

def my_rust_test(**kwargs):
    rust_test(**kwargs)
