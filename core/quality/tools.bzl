"""All quality tool rows, read from the generated registry and ordered by id."""

load("@dx_tools_registry//:tools_registry.bzl", "PACKED_TOOLS")
load(":tool_defs.bzl", "unpack_tool")

visibility("//...")

TOOLS = [unpack_tool(packed) for packed in PACKED_TOOLS]
