"""Rebuilds an upstream binary archive without debug data, beside the sources its binaries are built from."""

visibility("private")

def _prebuilt_archive_import_impl(ctx):
    return [DefaultInfo(files = depset([ctx.file.archive]))]

prebuilt_archive_import = rule(
    implementation = _prebuilt_archive_import_impl,
    doc = "Imports a binary archive built upstream, which a recipe's source bundle leaves out.",
    attrs = {"archive": attr.label(mandatory = True, allow_single_file = True, doc = "The .tar.gz archive.")},
)

def _stripped_archive_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".tar.gz")
    ctx.actions.run(
        executable = ctx.executable._repack,
        arguments = [ctx.executable._strip.path, ctx.file.upstream.path, out.path],
        inputs = [ctx.file.upstream],
        tools = [ctx.attr._strip[DefaultInfo].files_to_run],
        outputs = [out],
        mnemonic = "StripArchive",
        progress_message = "Stripping debug data from %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_stripped_archive = rule(
    implementation = _stripped_archive_impl,
    doc = "Strips debug data from every object and static library of an archive.",
    attrs = {
        "sources": attr.label(mandatory = True, allow_files = True, doc = "Source archives and licence texts of the binaries, for the recipe's source bundle."),
        "upstream": attr.label(mandatory = True, allow_single_file = True, doc = "The prebuilt_archive_import to strip."),
        "_repack": attr.label(default = ":strip_archive", cfg = "exec", executable = True),
        "_strip": attr.label(default = "@llvm//tools:llvm-strip", cfg = "exec", allow_files = True, executable = True),
    },
)

def stripped_archives(name, archives, repo):
    """Declares <name>_<platform>, the stripped copy of each archive of a stripped_archive_inputs repo.

    Args:
        name: Prefix of the target names.
        archives: File name of the upstream archive by platform key.
        repo: The stripped_archive_inputs repo that holds them.
    """
    for platform, archive in archives.items():
        prebuilt_archive_import(
            name = "{}_{}_upstream".format(name, platform),
            archive = "{}//:upstream/{}".format(repo, archive),
            tags = ["manual"],
        )
        _stripped_archive(
            name = "{}_{}".format(name, platform),
            sources = repo + "//:sources",
            tags = ["manual"],
            upstream = ":{}_{}_upstream".format(name, platform),
        )
