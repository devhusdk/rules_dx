"""The rules_dx files that the nested workspace copies, each with its package."""

visibility(["//core/quality/artifacts/acquire_test", "//core/quality/workspace_repo_test"])

def _nested_sources_impl(ctx):
    files = depset(
        ctx.files.srcs + [file for file in ctx.files.module_srcs if file.extension == "bzl"],
    ).to_list()
    manifest = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(
        manifest,
        "".join(["{}\t{}\n".format(file.owner.package, file.short_path) for file in files]),
    )
    return [DefaultInfo(
        files = depset([manifest]),
        runfiles = ctx.runfiles(files = files),
    )]

nested_sources = rule(
    implementation = _nested_sources_impl,
    doc = "A manifest with a `package<TAB>path` line for each file, and the files as runfiles.",
    attrs = {
        "module_srcs": attr.label_list(
            allow_files = True,
            doc = "Module sources, of which only the .bzl files are kept.",
        ),
        "srcs": attr.label_list(
            allow_files = True,
            doc = "Files that are kept whatever their extension is.",
        ),
    },
)
