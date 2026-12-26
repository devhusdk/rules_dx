"""Quality classes of the sources of Go targets."""

load("//core/quality:sources.bzl", "GO", "UPSTREAM_CC_CLASS_EXTENSIONS", "UPSTREAM_GO_EXTENSIONS")

visibility(["//go/private/..."])

GO_SOURCE_SPECS = [(GO, UPSTREAM_GO_EXTENSIONS)]

GO_AND_C_SOURCE_SPECS = GO_SOURCE_SPECS + [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp")]
