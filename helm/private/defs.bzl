"""Helm chart ownership for dx lint."""

load("//core:wrapper.bzl", "dx_declare_checked")
load(":checks.bzl", "HELM_CHECKS")
load(":library.bzl", _helm_library = "helm_library")

visibility(["//helm"])

def helm_library(name, **kwargs):
    """Owns one Helm chart, the package holding Chart.yaml, for dx lint."""
    dx_declare_checked(_helm_library, name = name, checks = HELM_CHECKS, **kwargs)
