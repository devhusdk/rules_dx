"""Providers of the OCI image quality wrapper."""

visibility(["//core/quality"])

OciImageQualityInfo = provider(
    doc = "The OCI layout directory and name of an image that dx lint scans.",
    fields = {
        "layout": "File: the OCI image layout directory the image rule produced.",
        "name": "string: target name of the image.",
        "structure_tests": "list of File: container-structure-test configs of the image.",
    },
)
