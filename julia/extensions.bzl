"""Public Julia module extensions."""

load("@rules_julia//julia:extensions.bzl", _julia = "julia")
load("@rules_julia//julia/pkg:extensions.bzl", _pkg = "pkg")

julia = _julia
julia_pkg = _pkg
