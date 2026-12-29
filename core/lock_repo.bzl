"""The cached repository rule that fetches the archives of a decoded dx lock, kept apart from //core:pins.bzl."""

load(":fetch.bzl", "fetch_pinned")
load(":netrc.bzl", "netrc_auth")
load(":package_metadata.bzl", "with_package_metadata", "write_locked_metadata")

visibility("//...")

FILES_TARGET = "__dx_files__"

_FILES_BUILD = """filegroup(
    name = "%s",
    srcs = glob(
        ["**"],
        exclude = ["BUILD.bazel"],
    ),
    visibility = ["//visibility:public"],
)
""" % FILES_TARGET

def _write_build_file(rctx, folder, text):
    path = rctx.path(folder)
    for entry in path.readdir() if path.exists else []:
        if entry.basename.lower() == "build.bazel":
            rctx.delete(entry)
    rctx.file(folder + "/BUILD.bazel", text)

def write_build_files(rctx, name, build, files_root):
    """Writes the BUILD files of one package. With a files_root, that folder is a package of its own: Bazel reads its BUILD.bazel before a file of the archive named BUILD, or named build on a disk that ignores case. A file or folder of the archive named BUILD.bazel in any case goes first, so every platform has the same files."""
    _write_build_file(rctx, name, with_package_metadata(build, [name]))
    if files_root:
        _write_build_file(rctx, name + "/" + files_root, with_package_metadata(_FILES_BUILD, [name]))

def _lock_repo_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    for package in lock["packages"]:
        name = package["name"]
        files = "/".join([part for part in [name, rctx.attr.files_root] if part])
        for archive in package.get("archives", []):
            fetch_pinned(
                rctx,
                urls = archive["urls"],
                auth = netrc_auth(rctx, archive["urls"]),
                sha256 = archive["sha256"],
                output = files,
                strip_components = 0 if archive.get("strip_prefix", "") else rctx.attr.strip_components,
                strip_prefix = archive.get("strip_prefix", ""),
                type = archive.get("type", ""),
            )
    for patch in rctx.attr.patches:
        rctx.patch(patch, strip = 1)
    for package in lock["packages"]:
        write_build_files(rctx, package["name"], rctx.attr.builds[package["name"]], rctx.attr.files_root)
    write_locked_metadata(rctx, lock["ecosystem"], lock["packages"])
    for path, text in rctx.attr.files.items():
        rctx.file(path, text)
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

lock_repo = repository_rule(
    implementation = _lock_repo_impl,
    attrs = {
        "builds": attr.string_dict(mandatory = True, doc = "The BUILD file text of each package, by package name."),
        "files": attr.string_dict(doc = "The text of each file to add to the unpacked packages, by its path in the repository."),
        "files_root": attr.string(doc = "The folder of each package that its archives unpack into. Its target FILES_TARGET lists the files; only a BUILD.bazel at the top of an archive, in any case, is replaced."),
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
        "patches": attr.label_list(doc = "Patches applied in order with strip 1 before the BUILD files are written."),
        "strip_components": attr.int(doc = "How many leading directories to strip from each archive of a lock that names no strip_prefix."),
    },
)

def _missing_lock_repo_impl(rctx):
    fail("%s does not exist; run `dx update --apply` to write it" % rctx.attr.lock)

missing_lock_repo = repository_rule(
    implementation = _missing_lock_repo_impl,
    doc = "Stands in for the hub of a lock that is not written yet, so its extension still creates the other hubs.",
    attrs = {"lock": attr.string(mandatory = True, doc = "The label of the lock.")},
)
