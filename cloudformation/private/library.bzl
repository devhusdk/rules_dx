"""The cloudformation_library rule."""

load("//core:wrapper.bzl", "dx_source_library")

visibility(["//cloudformation/private/quality"])

CLOUDFORMATION = "cloudformation"

cloudformation_library = dx_source_library(
    CLOUDFORMATION,
    ["yaml", "yml", "json", "template"],
    "CloudFormation template",
    schemas = True,
)
