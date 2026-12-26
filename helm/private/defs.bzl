"""Helm chart ownership for dx lint."""

load(":library.bzl", _helm_library = "helm_library")

visibility(["//helm"])

def helm_library(name, **kwargs):
    """Owns one Helm chart, the package holding Chart.yaml, for dx lint."""
    _helm_library(name = name, **kwargs)
