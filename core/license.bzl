"""License ids accepted through dx_licenses, the gate every restricted download reads, the file names of licence texts, and the package metadata a fetched archive's targets carry."""

visibility(["//android/...", "//apple/...", "//cc/...", "//core/...", "//cuda/...", "//deploy/...", "//msix/...", "//php/...", "//tools/prebuilt/..."])

APPLE_XCODE = "apple-xcode-license"
ANDROID_SDK = "android-sdk-license"
CUDA_EULA = "cuda-eula"
WINDOWS_SDK_BUILDTOOLS = "windows-sdk-buildtools"
VISUAL_STUDIO_BUILD_TOOLS = "visual-studio-build-tools"

TERMS_LABEL = "//core:licenses/pins.json"

LICENSE_IDS = [APPLE_XCODE, ANDROID_SDK, CUDA_EULA, WINDOWS_SDK_BUILDTOOLS, VISUAL_STUDIO_BUILD_TOOLS]

ACCEPTED_LABEL = "@dx_licenses//:accepted.json"

_TEXT_PREFIXES = ["LICENSE", "LICENCE", "COPYING", "NOTICE"]

def license_text_name(basename):
    """Returns whether a file name is a license or notice text."""
    upper = basename.upper()
    for prefix in _TEXT_PREFIXES:
        if upper.startswith(prefix):
            return True
    return False

_METADATA_PACKAGE = "_dx_package_metadata"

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
    """Points every target of a fetched repository at package metadata whose license targets hold its licence texts.

    The targets live in their own package, as gazelle's _gazelle_generated does, so they cannot clash with the
    archive's own; the texts are linked into it because their package need not export them. One license target
    per text keeps a NOTICE beside the licence it goes with.

    Args:
      rctx: repository context of the fetched archive.
      license: SPDX id of the archive's licence.
      texts: repository paths of the licence texts; empty means the licence-named files at the root.
      purl: package URL of the archive.
    """
    texts = texts or sorted([entry.basename for entry in rctx.path(".").readdir() if not entry.is_dir and license_text_name(entry.basename)])
    if not texts:
        fail("{} sets license but ships no licence text at its root".format(rctx.name))
    missing = [text for text in texts if not rctx.path(text).exists]
    if missing:
        fail("{} does not ship the licence texts {}".format(rctx.name, ", ".join(missing)))
    kind = "@package_metadata//licenses/spdx:" + license
    names = ["license_" + text.replace("/", "_") for text in texts]
    rctx.file("REPO.bazel", "repo(default_package_metadata = [{}])\n".format(repr("//{}:package_metadata".format(_METADATA_PACKAGE))))
    for text in texts:
        rctx.symlink(text, _METADATA_PACKAGE + "/" + text)
    rctx.file(_METADATA_PACKAGE + "/BUILD.bazel", _METADATA.format(attributes = repr([":" + name for name in names]), purl = repr(purl)) + "".join([
        _LICENSE.format(name = repr(name), kind = repr(kind), text = repr(text))
        for name, text in zip(names, texts)
    ]))

def unknown_ids(ids):
    """Returns the ids that are not a known license id."""
    return [name for name in ids if name not in LICENSE_IDS]

def accept_line(terms, ids):
    """Returns the dx_licenses.accept tag that accepts the current terms of ids; terms is the decoded TERMS_LABEL."""
    quoted = ", ".join(['"' + name + '"' for name in ids])
    pins = ", ".join(['"' + name + '": "' + terms[name]["terms_sha256"] + '"' for name in ids])
    return "dx_licenses.accept(ids = [" + quoted + "], terms_sha256 = {" + pins + "})"

def terms_errors(terms, tags):
    """Returns one error per pinned terms hash in the root module's accept tags that is not the current one in terms."""
    errors = []
    for tag in tags:
        for name, pinned in sorted(tag.terms_sha256.items()):
            if name not in tag.ids:
                errors.append("dx_licenses: terms_sha256 names " + name + ", which the same tag's ids do not list")
            elif name in terms and pinned != terms[name]["terms_sha256"]:
                errors.append("dx_licenses: terms of " + name + " changed: " + terms[name]["url"] + "; re-accept with " + accept_line(terms, [name]))
    return errors

def accepted_terms(terms, ids):
    """Returns the accepted.json object: each id mapped to the terms hash in terms it was accepted at."""
    return {name: terms[name]["terms_sha256"] for name in sorted(ids)}

def accepted_ids(mctx):
    """Returns the ids the root module accepted, read from the dx_licenses repo."""
    return sorted(json.decode(mctx.read(Label(ACCEPTED_LABEL))).keys())

def unaccepted(prefix, what, url, name):
    """Returns the error shown when the license is not accepted."""
    return prefix + ": the " + what + " (" + url + ") is not accepted; add dx_licenses.accept(ids = [\"" + name + "\"]) to the root MODULE.bazel"

def accepted(mctx, known):
    """Returns whether the root module accepted the known license."""
    return known in accepted_ids(mctx)
