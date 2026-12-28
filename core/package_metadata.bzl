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
    """Points every target of a fetched repository at its package metadata, with license targets that hold its licence texts when it names a license."""
    if license:
        texts = texts or sorted([entry.basename for entry in rctx.path(".").readdir() if not entry.is_dir and license_text_name(entry.basename)])
        if not texts:
            fail("{} sets license but ships no licence text at its root".format(rctx.name))
    else:
        texts = []
    missing = [text for text in texts if not rctx.path(text).exists]
    if missing:
        fail("{} does not ship the licence texts {}".format(rctx.name, ", ".join(missing)))
    names = ["license_" + text.replace("/", "_") for text in texts]
    rctx.file("REPO.bazel", "repo(default_package_metadata = [{}])\n".format(repr("//{}:package_metadata".format(PACKAGE_METADATA_FOLDER))))
    for text in texts:
        rctx.symlink(text, PACKAGE_METADATA_FOLDER + "/" + text)
    rctx.file(PACKAGE_METADATA_FOLDER + "/BUILD.bazel", _METADATA.format(attributes = repr([":" + name for name in names]), purl = repr(purl)) + "".join([
        _LICENSE.format(name = repr(name), kind = repr("@package_metadata//licenses/spdx:" + license), text = repr(text))
        for name, text in zip(names, texts)
    ]))

def pinned_purl(name, version, sha256, urls):
    """Returns the package URL of a pinned download, in the purl type of the registry its first URL points into."""
    url = urls[0].removeprefix("https://").split("/")
    kind, path = "generic", [name]
    if url[0] == "static.crates.io" and len(url) > 3:
        kind, path = "cargo", [url[2]]
    elif url[0] == "repo1.maven.org" and len(url) > 5:
        kind, path = "maven", [".".join(url[2:-3]), url[-3]]
    elif url[0] == "github.com" and len(url) > 3:
        kind, path = "github", url[1:3]
    builder = purl.builder().type(kind).name(path[-1]).version(version)
    if len(path) > 1:
        builder.namespace(path[0])
    if sha256:
        builder.add_qualifier("checksum", "sha256:" + sha256)
    return builder.build()

_PURL_TYPES = {
    "cabal": "hackage",
    "composer": "composer",
    "cpan": "cpan",
    "hex": "hex",
    "luarocks": "luarocks",
    "opam": "opam",
    "ruby": "gem",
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

def locked_metadata_build(ecosystem, packages):
    """Returns the BUILD file text of the folder that holds the package metadata of each locked package."""
    return 'load("@package_metadata//rules:package_metadata.bzl", "package_metadata")\n' + "".join([
        _LOCKED_METADATA.format(name = repr(package["name"]), purl = repr(_locked_purl(ecosystem, package)))
        for package in packages
    ])

def write_locked_metadata(rctx, ecosystem, packages):
    """Writes the package metadata of each locked package of a fetched repository."""
    rctx.file(PACKAGE_METADATA_FOLDER + "/BUILD.bazel", locked_metadata_build(ecosystem, packages))

def _default_metadata(names):
    return "default_package_metadata = [{}]".format(", ".join([repr("//{}:{}".format(PACKAGE_METADATA_FOLDER, name)) for name in names]))

def with_package_metadata(text, names):
    """Returns a BUILD file text with the package metadata of the locked packages `names` as the default of every target."""
    lines = text.split("\n")
    for index, line in enumerate(lines):
        if line.startswith("package("):
            lines[index] = "package({}, {}".format(_default_metadata(names), line.removeprefix("package("))
            return "\n".join(lines)
    return "package({})\n{}".format(_default_metadata(names), text)

def write_repo_metadata(rctx, ecosystem, package):
    """Points every target of a repository that holds one locked package at its package metadata."""
    write_locked_metadata(rctx, ecosystem, [package])
    rctx.file("REPO.bazel", "repo({})\n".format(_default_metadata([package["name"]])))
