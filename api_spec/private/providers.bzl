"""OpenAPI and AsyncAPI providers."""

visibility(["//api_spec", "//tools/docs/schema"])

ApiSpecInfo = provider(
    doc = "The root documents and the full document closure of an api_spec_library.",
    fields = {
        "files": "Depset of File: roots, refs and the files of every dep.",
        "roots": "List of File: the root documents of this library.",
    },
)
