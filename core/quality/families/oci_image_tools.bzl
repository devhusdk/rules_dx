"""Quality tool rows for the oci_image family."""

load("//core/quality:tool_defs.bzl", "row", "severity", "tool")

visibility(["//tools/..."])

TOOLS = [
    tool(
        id = "container_structure_test",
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
        severity = severity(floor = "warning"),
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
