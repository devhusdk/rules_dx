"""Dockerfile source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//dockerfile/private/quality:checks.bzl", "DOCKERFILE_CHECKS")
load(":library.bzl", _dockerfile_library = "dockerfile_library")

visibility(["//dockerfile"])

def dockerfile_library(name, **kwargs):
    """Owns the Dockerfiles of one package for dx lint (hadolint)."""
    dx_declare_checked(_dockerfile_library, name = name, checks = DOCKERFILE_CHECKS, **kwargs)
