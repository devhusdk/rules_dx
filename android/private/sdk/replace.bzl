"""Files of a borrowed Android SDK archive that are replaced by pinned prebuilts."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

REPLACEMENT_ATTRS = {
    "replacements": attr.string(doc = "JSON map of file name to [urls, sha256] of the executables that replace those of the archive."),
}

def replace_files(ctx, replacements, directory):
    """Downloads each replacement over the file of the same name under directory."""
    for name, pin in json.decode(replacements or "{}").items():
        ctx.delete(directory + name)
        fetch_pinned(ctx, urls = pin[0], sha256 = pin[1], download_as = directory + name, executable = True)
