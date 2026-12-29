"""Providers for Rego rules."""

visibility(["//rego/private/quality", "//rego/tests"])

RegoInfo = provider(
    doc = "Transitive Rego sources and data of a rego_library.",
    fields = {
        "rego_version": "int: 0 or 1, the Rego version of this target's srcs.",
        "transitive_data": "depset[File]: data files (.json, .yaml, .yml) of this library and its deps.",
        "transitive_srcs": "depset[File]: .rego files of this library and its deps.",
    },
)
