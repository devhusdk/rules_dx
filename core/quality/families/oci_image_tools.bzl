"""Quality tool rows for the oci_image family."""

load("//core/quality:tool_defs.bzl", "NO_MARKERS", "row", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "container_structure_test",
        suppressions = NO_MARKERS,
        adapters = {"typecheck": ["oci_image"]},
        support = [
            row(
                capability = "typecheck",
                classes = ["oci_image"],
                family = "oci_image",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
    tool(
        id = "trivy_image_config",
        suppressions = NO_MARKERS,
        adapters = {"lint": ["oci_image"]},
        concerns = {"lint": "security"},
        support = [
            row(
                capability = "lint",
                classes = ["oci_image"],
                family = "oci_image",
                fix = "check_only",
                transport = "single",
            ),
        ],
    ),
]
