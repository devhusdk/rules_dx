"""The pinned Git for Windows, cut down to the files local repositories need."""

load("//core:fetch.bzl", "fetch_pin")
load("//core:seven_zip.bzl", "seven_zip_extract", "seven_zip_extractors", "seven_zip_fetch")
load("//core/pins:dx_portable_git.bzl", "DATA")
load("//core/pins:dx_seven_zip.bzl", _SEVEN_ZIP = "DATA")

visibility("private")

_ARCHIVE = "git.7z.exe"

_EXTRACTOR = "extractor"

_GIT_DLLS = [
    "libiconv-2.dll",
    "libintl-8.dll",
    "libpcre2-8-0.dll",
    "libz-1.dll",
]

_PATHS = [
    "cmd/git.exe",
    "etc/fstab",
    "etc/gitconfig",
    "usr/bin/basename.exe",
    "usr/bin/cat.exe",
    "usr/bin/expr.exe",
    "usr/bin/msys-2.0.dll",
    "usr/bin/msys-gcc_s-seh-1.dll",
    "usr/bin/msys-gmp-10.dll",
    "usr/bin/msys-iconv-2.dll",
    "usr/bin/msys-intl-8.dll",
    "usr/bin/sed.exe",
    "usr/bin/sh.exe",
    "usr/bin/sort.exe",
    "usr/bin/uname.exe",
    "usr/bin/wc.exe",
]

_PREFIX_PATHS = [
    "bin/git-receive-pack.exe",
    "bin/git-upload-pack.exe",
    "bin/git.exe",
    "libexec/git-core/git-sh-i18n",
    "libexec/git-core/git-sh-i18n--envsubst.exe",
    "libexec/git-core/git-sh-setup",
    "libexec/git-core/git-submodule",
    "libexec/git-core/git.exe",
    "share/git-core/templates",
] + ["bin/" + dll for dll in _GIT_DLLS] + ["libexec/git-core/" + dll for dll in _GIT_DLLS]

_BUILD = """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "git",
    srcs = ["cmd/git.exe"],
    data = glob(["*/**"]),
)
"""

def _portable_git_impl(rctx):
    pin = DATA["cells"][rctx.attr.cell]
    paths = _PATHS + [pin["prefix"] + "/" + path for path in _PREFIX_PATHS]
    fetch_pin(rctx, pin, download_as = _ARCHIVE)
    extractor = seven_zip_fetch(rctx, seven_zip_extractors(_SEVEN_ZIP["cells"]), _EXTRACTOR)
    seven_zip_extract(rctx, extractor, _ARCHIVE, ".", ["-i!" + path for path in paths])
    for path in paths:
        if not rctx.path(path).exists:
            fail("{} holds no {}".format(pin["urls"][0], path))
    rctx.delete(_ARCHIVE)
    rctx.delete(_EXTRACTOR)
    rctx.file("BUILD.bazel", _BUILD, executable = False)
    return rctx.repo_metadata(reproducible = True)

portable_git = repository_rule(
    implementation = _portable_git_impl,
    attrs = {
        "cell": attr.string(mandatory = True, values = DATA["cells"].keys()),
    },
    doc = "Unpacks the pinned PortableGit archive of one Windows cell; the git target is its git.exe with everything it runs as runfiles.",
)
