"""The licence texts that ship next to the release assets of their own."""

load("//cli/prebuilt:tools.bzl", "NOTICE_TOOLS", "TOOLS")
load(":inventory.bzl", "shipped_inventory")
load(":notice.bzl", "notice_bundle")

visibility("private")

def tool_notices(name):
    """Declares <tool>_notice, the licence texts of the crates a tool links, for every tool of NOTICE_TOOLS, and their filegroup `name`."""
    for tool in NOTICE_TOOLS:
        source = Label(TOOLS[tool].source)
        root = "//{}:{}".format(source.package, source.name)
        shipped_inventory(
            name = tool + "_inventory",
            app = root,
        )
        notice_bundle(
            name = tool,
            inventory = ":" + tool + "_inventory",
            root = root,
            texts = [":" + tool + "_inventory_texts"],
        )
    native.filegroup(
        name = name,
        srcs = [":" + tool + "_notice" for tool in NOTICE_TOOLS],
    )
