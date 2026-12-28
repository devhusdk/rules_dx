"""The cached hex repository: the locked Hex releases of one dx lock."""

load("//elixir/private:hex.bzl", "hex_extract")
load("//elixir/private:sources.bzl", "ELIXIR_SOURCE_GLOBS")

visibility(["//elixir/..."])

_APP = "app:"

_DEFS = {
    "elixir": str(Label("//elixir/private:defs.bzl")),
    "erlang": str(Label("//erlang/private:defs.bzl")),
}

_ELIXIR_DATA = '    data = glob(["**"], exclude = %s, allow_empty = True),' % json.encode(["BUILD.bazel", "priv/**"] + ELIXIR_SOURCE_GLOBS)

def build_file(package, lang = "elixir"):
    """Returns the BUILD file text of a decoded lock package built by the `lang` rules."""
    name = package["name"]
    apps = [entry.removeprefix(_APP) for entry in package.get("provides", []) if entry.startswith(_APP)]
    return "\n".join([
        'load("%s", "%s_COMPATIBLE_WITH", "%s_app")' % (_DEFS[lang], lang.upper(), lang),
        "",
        "%s_app(" % lang,
        '    name = "%s",' % name,
    ] + ['    app_name = "%s",' % app for app in apps if app != name] + ([_ELIXIR_DATA, '    mix_exs = "mix.exs",'] if lang == "elixir" else []) + [
        '    app_version = "%s",' % package["version"],
        "    target_compatible_with = %s_COMPATIBLE_WITH," % lang.upper(),
        '    visibility = ["//visibility:public"],',
        "    deps = %s," % json.encode(["//" + dep for dep in package.get("deps", [])]),
        "    warnings_as_errors = False,",
        ")",
        "",
    ])

def assets_build_file(package):
    """Returns the BUILD file text of a decoded lock package that holds only files."""
    return "\n".join([
        "filegroup(",
        '    name = "%s",' % package["name"],
        '    srcs = glob(["**"], exclude = ["BUILD.bazel"]),',
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

def package_folder(package):
    """Returns the path of the folder a decoded lock package uses in its archive, with a leading slash, or an empty string for the whole archive."""
    sparse = package.get("extra", {}).get("sparse")
    return "/" + sparse if sparse else ""

def _written_build_file(rctx, package):
    if package.get("extra", {}).get("assets"):
        return assets_build_file(package)
    return build_file(package, "elixir" if rctx.path(package["name"] + "/" + rctx.attr.manifest).exists else "erlang")

def _hex_repo_impl(rctx):
    packages = json.decode(rctx.attr.lock)["packages"]
    hex_extract(rctx, [struct(
        output = package["name"] + package_folder(package),
        package = package["name"],
        sha256 = archive["sha256"],
        strip_prefix = archive["strip_prefix"] + package_folder(package) if archive.get("strip_prefix") else "",
        urls = archive["urls"],
        version = package["version"],
    ) for package in packages for archive in package["archives"]])
    for package in packages:
        name = package["name"]
        annotated = rctx.attr.build_files.get(name)
        rctx.file(name + "/BUILD.bazel", rctx.read(annotated) if annotated else _written_build_file(rctx, package))
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

hex_repo = repository_rule(
    implementation = _hex_repo_impl,
    attrs = {
        "build_files": attr.string_keyed_label_dict(allow_files = True, doc = "The BUILD files that replace the written ones, by package name."),
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
        "manifest": attr.string(mandatory = True, doc = "The hex manifest file name that marks an Elixir package."),
    },
    doc = "Fetches and extracts every Hex release of one dx lock.",
)
