"""The rules_dx files whose contents an analysis-only nested consumer can see."""

# Only build actions read these; query and cquery never do.
COMPILED_SOURCE_EXTENSIONS = [
    "c",
    "cc",
    "cpp",
    "cs",
    "dart",
    "go",
    "h",
    "hpp",
    "java",
    "kt",
    "rs",
    "scala",
    "swift",
    "zig",
]

def _analysis_srcs_impl(ctx):
    files = [
        file
        for file in ctx.files.srcs
        if file.extension not in COMPILED_SOURCE_EXTENSIONS
    ]
    return [DefaultInfo(files = depset(files), runfiles = ctx.runfiles(files = files))]

analysis_srcs = rule(
    implementation = _analysis_srcs_impl,
    doc = "The files of `srcs` minus compiled-language sources.",
    attrs = {
        "srcs": attr.label_list(
            allow_files = True,
            doc = "Module sources, usually `//:module_srcs`.",
        ),
    },
)
