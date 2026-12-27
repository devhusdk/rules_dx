"""The cached repository rule that fetches the archives of a decoded dx lock, kept apart from //core:pins.bzl."""

load(":fetch.bzl", "fetch_pinned")

visibility("//...")

def _lock_repo_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    for package in lock["packages"]:
        name = package["name"]
        files = "/".join([part for part in [name, rctx.attr.files_root] if part])
        for archive in package.get("archives", []):
            fetch_pinned(
                rctx,
                urls = archive["urls"],
                sha256 = archive["sha256"],
                output = files,
                strip_prefix = archive.get("strip_prefix", ""),
                type = archive.get("type", ""),
            )
        for build in ["BUILD", "BUILD.bazel"] if rctx.attr.files_root else []:
            rctx.delete(files + "/" + build)
        rctx.file(name + "/BUILD.bazel", rctx.attr.builds[name])
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

lock_repo = repository_rule(
    implementation = _lock_repo_impl,
    attrs = {
        "builds": attr.string_dict(mandatory = True, doc = "The BUILD file text of each package, by package name."),
        "files_root": attr.string(doc = "The folder of each package that its archives unpack into. A BUILD file at the top of an archive is removed there, because it would hide the files."),
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
    },
)
