"""Fetches the pinned AOSP projects that build aapt2 and zipalign into one repository."""

load("@package_metadata//purl:purl.bzl", "purl")
load("//android/private/sdk:repos.bzl", "BUILD_TOOLS")
load("//core:package_metadata.bzl", "license_text_name", "write_package_metadata")

visibility("//...")

_BAZEL_FILES = ["BUILD", "BUILD.bazel", "MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"]

_VERSION_H = """#pragma once
#include <string>
namespace android::build {{
inline std::string GetBuildNumber() {{ return "{build_number}"; }}
}}
"""

_GTEST_PROD_H = """#pragma once
#define FRIEND_TEST(test_case_name, test_name) friend class test_case_name##_##test_name##_Test
"""

def _git(rctx, git, directory, arguments):
    result = rctx.execute([git, "-C", directory, "-c", "core.autocrlf=false"] + arguments, timeout = 1800)
    if result.return_code != 0:
        fail("{}: git {} failed in {}:\n{}".format(rctx.name, " ".join(arguments), directory, result.stderr))

def _fetch(rctx, git, url, source):
    directory = source["path"]
    _git(rctx, git, ".", ["init", "-q", directory])
    _git(rctx, git, directory, ["remote", "add", "origin", url.format(project = source["project"])])
    if "sparse" in source:
        _git(rctx, git, directory, ["sparse-checkout", "set"] + source["sparse"])
    _git(rctx, git, directory, ["fetch", "-q", "--depth=1", "--filter=blob:none", "origin", source["commit"]])
    _git(rctx, git, directory, ["checkout", "-q", source["commit"]])
    rctx.delete(directory + "/.git")

def _walk(rctx, top):
    files = []
    pending = [rctx.path(top)]
    prefix = str(rctx.path(".")) + "/"
    for _ in range(1000000):
        if not pending:
            break
        for child in pending.pop().readdir():
            if child.is_dir:
                pending.append(child)
            else:
                files.append(str(child).removeprefix(prefix))
    return files

def _aosp_sources_impl(rctx):
    pins = json.decode(rctx.read(rctx.attr.pins))
    if pins["build_tools"] != BUILD_TOOLS:
        fail("{}: the pins are for build-tools {}, but the Android SDK pins {}".format(rctx.attr.pins, pins["build_tools"], BUILD_TOOLS))
    git = rctx.which("git")
    if not git:
        fail("{} needs git on PATH to fetch the AOSP sources".format(rctx.name))
    texts = []
    for _, source in sorted(pins["sources"].items()):
        _fetch(rctx, git, pins["url"], source)
        for path in _walk(rctx, source["path"]):
            name = path.rpartition("/")[2]
            if name in _BAZEL_FILES:
                rctx.delete(path)
            elif license_text_name(name):
                texts.append(path)
    for _, source in sorted(pins["sources"].items()):
        for patch in source.get("patches", []):
            rctx.patch(Label(patch), strip = 1)
    rctx.file("gen/build/version.h", _VERSION_H.format(build_number = pins["build_number"]))
    rctx.file("gen/gtest/gtest_prod.h", _GTEST_PROD_H)
    rctx.file("BUILD.bazel", rctx.read(rctx.attr.build))
    write_package_metadata(rctx, "Apache-2.0", sorted(texts), purl.builder().type("generic").name("aosp").version(pins["tag"]).build())
    return rctx.repo_metadata(reproducible = True)

aosp_sources_repo = repository_rule(
    implementation = _aosp_sources_impl,
    doc = "Fetches each project of the pins at its commit with the host's git, which verifies the content against the commit.",
    attrs = {
        "build": attr.label(mandatory = True, allow_single_file = True, doc = "BUILD file of the repository."),
        "pins": attr.label(mandatory = True, allow_single_file = True, doc = "JSON file of the projects and their commits."),
    },
)
