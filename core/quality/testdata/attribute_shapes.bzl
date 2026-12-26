"""A rule that lists source files through every shape of label attribute, for the tests of unrecognized rules."""

visibility(["//core/quality/testdata"])

def _attribute_shapes_impl(_ctx):
    return []

attribute_shapes = rule(
    implementation = _attribute_shapes_impl,
    attrs = {
        "additional_compiler_inputs": attr.label_list(allow_files = True, doc = "Files a compiler reads."),
        "assets": attr.label_list(allow_files = True, doc = "Files to copy."),
        "compile_data": attr.label_list(allow_files = True, doc = "Files for compile time."),
        "data": attr.label_list(allow_files = True, doc = "Files for run time."),
        "embedsrcs": attr.label_list(allow_files = True, doc = "Files to embed."),
        "label": attr.label(allow_single_file = True, doc = "One source."),
        "label_keyed_string_dict": attr.label_keyed_string_dict(allow_files = True, doc = "Text by source."),
        "label_list": attr.label_list(allow_files = True, doc = "Several sources."),
        "label_list_dict": attr.label_list_dict(allow_files = True, doc = "Several sources by name."),
        "resources": attr.label_list(allow_files = True, doc = "Files to package."),
        "string_keyed_label_dict": attr.string_keyed_label_dict(allow_files = True, doc = "One source by name."),
        "strings": attr.string_list(doc = "Names that are no labels."),
        "unset": attr.label(allow_single_file = True, doc = "A source that the target leaves out."),
    },
    doc = "Lists source files and gives no providers.",
)
