"""A wrapped library that quality checks visit, unlike the rules of subject.bzl."""

load("//core:wrapper.bzl", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_wrap")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(":subject.bzl", "build_leaf")

visibility("private")

_linted_library_forward = dx_library_forward_rule(
    dx_language_spec(what = "linted_library", quality_specs = [("starlark", ["bzl"])], allow_files = [".bzl"]),
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        runtime = "besteffort",
    ),
)

def linted_library(name, srcs, **kwargs):
    """Declares a wrapped library that reports its Starlark srcs to quality checks."""
    dx_wrap(name, build_leaf, _linted_library_forward, quality_srcs = srcs, **kwargs)
