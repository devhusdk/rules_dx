"""The rules_dx files an analysis-only nested consumer reads, and placeholders for the rest."""

visibility(["//tools/testing/consumer"])

ANALYSIS_BASENAMES = [
    ".bazelversion",
    "BUILD",
    "downloader.cfg",
    "dscanner_githash.txt",
]

ANALYSIS_EXTENSIONS = [
    "bazel",
    "build",
    "bzl",
    "json",
    "lock",
    "mod",
    "patch",
    "sum",
    "toml",
    "yaml",
]

def _analysis_srcs_impl(ctx):
    placeholder = ctx.actions.declare_file(ctx.label.name + ".placeholder")
    ctx.actions.write(placeholder, "analysis_srcs of rules_dx dropped this file\n")
    kept = []
    placeholders = {}
    for file in ctx.files.srcs:
        if file.basename in ANALYSIS_BASENAMES or file.extension in ANALYSIS_EXTENSIONS:
            kept.append(file)
        else:
            placeholders[file.short_path] = placeholder
    return [
        DefaultInfo(
            files = depset(kept),
            runfiles = ctx.runfiles(files = kept, symlinks = placeholders),
        ),
        OutputGroupInfo(placeholder = depset([placeholder])),
    ]

analysis_srcs = rule(
    implementation = _analysis_srcs_impl,
    doc = "The analysis inputs of `srcs`, with a placeholder at the path of every other file.",
    attrs = {
        "srcs": attr.label_list(
            allow_files = True,
            doc = "Module sources, usually `//:module_srcs`.",
        ),
    },
)
