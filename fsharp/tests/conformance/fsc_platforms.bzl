"""The platforms the F# typecheck fixture is built for."""

load("//core:platform_key.bzl", "only_on")
load("//core/quality:tools.bzl", "TOOLS")

visibility("private")

FSC_COMPATIBLE_WITH = only_on([
    Label("//tools/testing/conformance:" + platform)
    for tool in TOOLS
    if tool.id == "fsc"
    for record in tool.support
    for platform in record["platforms"]
])
