"""Terraform source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//terraform/private/quality:checks.bzl", "TERRAFORM_CHECKS")
load(":library.bzl", _terraform_library = "terraform_library")

visibility(["//terraform"])

def terraform_library(name, **kwargs):
    """Owns the Terraform files of one module for dx format and lint."""
    dx_declare_checked(_terraform_library, name = name, checks = TERRAFORM_CHECKS, **kwargs)
