"""The cached hex repository: the locked Hex releases of one dx lock."""

load("//core:fetch.bzl", "fetch_pinned")

visibility(["//elixir/..."])

_DEFS = {
    "elixir": str(Label("//elixir/private:defs.bzl")),
    "erlang": str(Label("//erlang/private:defs.bzl")),
}

def build_file(package, lang = "elixir"):
    """Returns the BUILD file text of a decoded lock package built by the `lang` rules."""
    name = package["name"]
    return "\n".join([
        'load("%s", "%s_COMPATIBLE_WITH", "%s_app")' % (_DEFS[lang], lang.upper(), lang),
        "",
        "%s_app(" % lang,
        '    name = "%s",' % name,
        '    app_name = "%s",' % name,
        '    app_version = "%s",' % package["version"],
        "    target_compatible_with = %s_COMPATIBLE_WITH," % lang.upper(),
        '    visibility = ["//visibility:public"],',
        "    deps = %s," % json.encode(["//" + dep for dep in package.get("deps", [])]),
        "    warnings_as_errors = False,",
        ")",
        "",
    ])

def _hex_repo_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    for package in lock["packages"]:
        name = package["name"]
        scratch = "_hex_" + name
        for archive in package["archives"]:
            fetch_pinned(
                rctx,
                urls = archive["urls"],
                sha256 = archive["sha256"],
                canonical_id = " ".join(archive["urls"]),
                output = scratch,
                type = "tar",
            )
            rctx.extract(scratch + "/contents.tar.gz", output = name)
            rctx.delete(scratch)
        lang = "elixir" if rctx.path(name + "/" + rctx.attr.manifest).exists else "erlang"
        rctx.file(name + "/BUILD.bazel", build_file(package, lang))
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

hex_repo = repository_rule(
    implementation = _hex_repo_impl,
    attrs = {
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
        "manifest": attr.string(mandatory = True, doc = "The hex manifest file name that marks an Elixir package."),
    },
    doc = "Fetches and extracts every Hex release of one dx lock.",
)
