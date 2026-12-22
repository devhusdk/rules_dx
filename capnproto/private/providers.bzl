"""Providers of the Cap'n Proto rules."""

visibility(["//capnproto", "//capnproto/tests", "//core/quality"])

CapnprotoInfo = provider(
    doc = "Cap'n Proto schemas of one library and its transitive dependencies.",
    fields = {
        "direct_deps": "List[string]: labels of the capnproto_library targets named in deps.",
        "direct_srcs": "List[File]: schemas owned by this library.",
        "direct_staged": "List[File]: the staged copy of each of direct_srcs, in the same order.",
        "stage_root": "string: exec path of the import root direct_staged lives under.",
        "stage_roots": "depset[string]: import roots of this library, the bundled schemas and every dependency.",
        "staged": "depset[File]: staged schemas under stage_roots.",
        "transitive_srcs": "depset[File]: schemas of this library and every dependency.",
        "transitive_imports": "depset[struct(path, file, staged)]: every schema an import can reach, with its path from the import root and its staged copy.",
    },
)
