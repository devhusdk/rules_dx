"""Quality classes and quality tools of Julia sources."""

visibility(["//julia/private", "//julia/private/quality"])

JULIA_QUALITY_TOOLS = {"julia_format": Label("//julia/private/tools:julia_format")}

JULIA_SOURCE_SPECS = [("julia", "jl")]
