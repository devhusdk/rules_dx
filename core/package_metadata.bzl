"""The file names of licence texts and the package metadata a fetched archive's targets carry, apart from //core:license.bzl so cached repository rules load nothing else."""

visibility(["//...", "@rules_rs//..."])

_TEXT_PREFIXES = ["LICENSE", "LICENCE", "COPYING", "NOTICE"]

def license_text_name(basename):
    """Returns whether a file name is a license or notice text."""
    upper = basename.upper()
    for prefix in _TEXT_PREFIXES:
        if upper.startswith(prefix):
            return True
    return False

def license_text_path(path):
    """Returns whether a file is a license or notice text, or lies in a directory named like one, such as LICENSES/."""
    return any([license_text_name(part) for part in path.split("/")])

_PACKAGE_APART_FROM_ARCHIVE_TARGETS = "_dx_package_metadata"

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
    rctx.file("REPO.bazel", "repo(default_package_metadata = [{}])\n".format(repr("//{}:package_metadata".format(_PACKAGE_APART_FROM_ARCHIVE_TARGETS))))
    for text in texts:
        rctx.symlink(text, _PACKAGE_APART_FROM_ARCHIVE_TARGETS + "/" + text)
    rctx.file(_PACKAGE_APART_FROM_ARCHIVE_TARGETS + "/BUILD.bazel", _METADATA.format(attributes = repr([":" + name for name in names]), purl = repr(purl)) + "".join([
        _LICENSE.format(name = repr(name), kind = repr(kind), text = repr(text))
        for name, text in zip(names, texts)
    ]))
