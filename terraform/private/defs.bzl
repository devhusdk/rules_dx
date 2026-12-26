"""Terraform source ownership for dx quality."""

load(":library.bzl", _terraform_library = "terraform_library")

visibility(["//terraform"])

def terraform_library(name, **kwargs):
    """Owns the Terraform files of one module for dx format and lint."""
    _terraform_library(name = name, **kwargs)
