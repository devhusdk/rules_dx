"""The cached repository rule that fetches the archives of a decoded dx lock, kept apart from //core:pins.bzl."""

load(":fetch.bzl", "fetch_pinned")

visibility(["//core/...", "//ocaml/..."])

def _lock_repo_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    for package in lock["packages"]:
        name = package["name"]
        for archive in package.get("archives", []):
            fetch_pinned(
                rctx,
                urls = archive["urls"],
                sha256 = archive["sha256"],
                canonical_id = " ".join(archive["urls"]),
                output = name,
                strip_prefix = archive.get("strip_prefix", ""),
                type = archive.get("type", ""),
            )
        rctx.file(name + "/BUILD.bazel", rctx.attr.builds[name])
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

lock_repo = repository_rule(
    implementation = _lock_repo_impl,
    attrs = {
        "builds": attr.string_dict(mandatory = True, doc = "The BUILD file text of each package, by package name."),
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
    },
)
