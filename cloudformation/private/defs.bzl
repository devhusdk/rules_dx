"""CloudFormation template ownership for dx lint."""

load("//core:wrapper.bzl", "dx_source_library")

visibility(["//cloudformation"])

cloudformation_library = dx_source_library(
    "cloudformation",
    ["yaml", "yml", "json", "template"],
    "CloudFormation template",
    schemas = True,
)
