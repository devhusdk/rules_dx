"""Providers of the Avro rules."""

visibility(["//avro", "//avro/tests", "//core/quality", "//tools/docs/avro"])

AvroInfo = provider(
    doc = "Avro schemas of one library and its transitive dependencies.",
    fields = {
        "direct_srcs": "List[File]: schemas owned by this library.",
        "transitive_srcs": "depset[File]: schemas of this library and every dependency.",
    },
)
