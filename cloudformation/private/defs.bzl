"""CloudFormation template ownership for dx lint."""

load("//cloudformation/private/quality:checks.bzl", "CLOUDFORMATION_CHECKS")
load("//core:wrapper.bzl", "dx_declare_checked")
load(":library.bzl", _cloudformation_library = "cloudformation_library")

visibility(["//cloudformation"])

def cloudformation_library(name, **kwargs):
    """Owns the CloudFormation template files of one package for dx quality."""
    dx_declare_checked(_cloudformation_library, name = name, checks = CLOUDFORMATION_CHECKS, **kwargs)
