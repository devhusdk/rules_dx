"""The file names of licence texts and the package metadata the targets of fetched packages carry, apart from //core:license.bzl so cached repository rules load nothing else."""

load("@package_metadata//purl:purl.bzl", "purl")

visibility("//...")

_TEXT_PREFIXES = ["LICENSE", "LICENCE", "COPYING", "NOTICE"]

def license_text_name(basename):
    """Returns whether a file name is a license or notice text."""
    upper = basename.upper()
    for prefix in _TEXT_PREFIXES:
        if upper.startswith(prefix):
            return True
    return False

PACKAGE_METADATA_FOLDER = "_dx_package_metadata"

_METADATA = """load("@package_metadata//licenses/rules:license.bzl", "license")
load("@package_metadata//rules:package_metadata.bzl", "package_metadata")

package_metadata(
    name = "package_metadata",
    attributes = {attributes},
    purl = {purl},
    visibility = ["//visibility:public"],
)
"""

_LICENSE = """
license(
    name = {name},
    kind = {kind},
    text = {text},
)
"""

def write_package_metadata(rctx, license, texts, purl):
    """Points every target of a fetched repository at package metadata whose license targets hold its licence texts."""
    texts = texts or sorted([entry.basename for entry in rctx.path(".").readdir() if not entry.is_dir and license_text_name(entry.basename)])
    if not texts:
        fail("{} sets license but ships no licence text at its root".format(rctx.name))
    missing = [text for text in texts if not rctx.path(text).exists]
    if missing:
        fail("{} does not ship the licence texts {}".format(rctx.name, ", ".join(missing)))
    kind = "@package_metadata//licenses/spdx:" + license
    names = ["license_" + text.replace("/", "_") for text in texts]
    rctx.file("REPO.bazel", "repo(default_package_metadata = [{}])\n".format(repr("//{}:package_metadata".format(PACKAGE_METADATA_FOLDER))))
    for text in texts:
        rctx.symlink(text, PACKAGE_METADATA_FOLDER + "/" + text)
    rctx.file(PACKAGE_METADATA_FOLDER + "/BUILD.bazel", _METADATA.format(attributes = repr([":" + name for name in names]), purl = repr(purl)) + "".join([
        _LICENSE.format(name = repr(name), kind = repr(kind), text = repr(text))
        for name, text in zip(names, texts)
    ]))

_PURL_TYPES = {
    "composer": "composer",
    "cpan": "cpan",
    "luarocks": "luarocks",
    "opam": "opam",
    "swiftpm": "swift",
}

_LOCKED_METADATA = """
package_metadata(
    name = {name},
    purl = {purl},
    visibility = ["//visibility:public"],
)
"""

def _locked_purl(ecosystem, package):
    kind = _PURL_TYPES.get(ecosystem, "generic")
    path = package["name"].split("/")
    archives = package.get("archives", [])
    url = archives[0]["urls"][0].removeprefix("https://").split("/") if archives else []
    if kind == "swift":
        if len(url) > 2:
            path = url[:2] + [url[2].removesuffix(".git")]
        else:
            kind = "generic"
    elif kind == "cpan":
        if "authors" in url:
            path = [url[-2]] + path
        else:
            kind = "generic"
    builder = purl.builder().type(kind).name(path[-1]).version(package["version"])
    if len(path) > 1:
        builder.namespace("/".join(path[:-1]))
    if len(archives) == 1:
        builder.add_qualifier("checksum", "sha256:" + archives[0]["sha256"])
    return builder.build()

def lock_package_metadata_build(lock):
    """Returns the BUILD file text of the folder that holds the package metadata of each package of a decoded dx lock."""
    return 'load("@package_metadata//rules:package_metadata.bzl", "package_metadata")\n' + "".join([
        _LOCKED_METADATA.format(name = repr(package["name"]), purl = repr(_locked_purl(lock["ecosystem"], package)))
        for package in lock["packages"]
    ])

def with_package_metadata(text, package):
    """Returns the BUILD file text of one locked package with its package metadata as the default of every target."""
    metadata = "default_package_metadata = [{}]".format(repr("//{}:{}".format(PACKAGE_METADATA_FOLDER, package)))
    lines = text.split("\n")
    for index, line in enumerate(lines):
        if line.startswith("package("):
            lines[index] = "package({}, {}".format(metadata, line.removeprefix("package("))
            return "\n".join(lines)
    return "package({})\n{}".format(metadata, text)
