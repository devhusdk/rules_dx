"""All quality tool rows, read from the generated registry and ordered by id."""

load(":tool_defs.bzl", "unpack_tool")
load(":tools_registry.bzl", "PACKED_TOOLS")

visibility("//...")

TOOLS = [unpack_tool(packed) for packed in PACKED_TOOLS]

CONFIG_FILES = sorted({file: None for tool in TOOLS for file in tool.config.files}.keys())
