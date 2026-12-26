"""The cloudformation_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility("private")

cloudformation_library = dx_source_library(
    "cloudformation",
    ["yaml", "yml", "json", "template"],
    "CloudFormation template",
    schemas = True,
)
