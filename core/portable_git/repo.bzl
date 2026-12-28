"""The pinned Git for Windows, cut down to the files local repositories need."""

load("@dx_pins_data//:dx_portable_git.bzl", "DATA")
load("@dx_pins_data//:dx_seven_zip.bzl", _SEVEN_ZIP = "DATA")
load("//core:fetch.bzl", "fetch_pin")
load("//core:seven_zip.bzl", "seven_zip_extract", "seven_zip_extractors", "seven_zip_fetch")

visibility("private")

_ARCHIVE = "git.7z.exe"

_PATHS = [
    "cmd/git.exe",
    "etc/fstab",
    "etc/gitconfig",
    "usr/bin/msys-2.0.dll",
    "usr/bin/sh.exe",
]

_PREFIX_PATHS = [
    "bin/git-receive-pack.exe",
    "bin/git-upload-pack.exe",
    "bin/git.exe",
    "bin/libiconv-2.dll",
    "bin/libintl-8.dll",
    "bin/libpcre2-8-0.dll",
    "bin/libz-1.dll",
    "share/git-core/templates/info/exclude",
]

_CELL_PREFIX_PATHS = {
    "windows_arm64": ["bin/libunwind.dll"],
    "windows_x86_64": [],
}

_BUILD = """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "files",
    srcs = {files},
)

filegroup(
    name = "git",
    srcs = [{git}],
    data = [":files"],
)
"""

def _portable_git_impl(rctx):
    pin = DATA["cells"][rctx.attr.cell]
    prefix_paths = _PREFIX_PATHS + _CELL_PREFIX_PATHS[rctx.attr.cell]
    paths = _PATHS + [pin["prefix"] + "/" + path for path in prefix_paths]
    fetch_pin(rctx, pin, download_as = _ARCHIVE)
    extractor = seven_zip_fetch(rctx, seven_zip_extractors(_SEVEN_ZIP["cells"]), "extractor")
    seven_zip_extract(rctx, extractor, _ARCHIVE, ".", ["-i!" + path for path in paths])
    for path in paths:
        if not rctx.path(path).exists:
            fail("{} holds no {}".format(pin["urls"][0], path))
    rctx.delete(_ARCHIVE)
    rctx.file("BUILD.bazel", _BUILD.format(files = repr(paths), git = repr(pin["prefix"] + "/bin/git.exe")), executable = False)
    return rctx.repo_metadata(reproducible = True)

portable_git = repository_rule(
    implementation = _portable_git_impl,
    attrs = {
        "cell": attr.string(mandatory = True, values = DATA["cells"].keys()),
    },
    doc = "Unpacks the pinned PortableGit archive of one Windows cell; the git target is the git.exe that the cmd/git.exe wrapper starts as a second process, with everything it runs as runfiles.",
)
