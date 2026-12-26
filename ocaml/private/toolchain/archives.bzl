"""The repository rule that installs the pinned conda-forge OCaml packages of one cell."""

load("//core:fetch.bzl", "fetch_pinned")
load(":ocaml.bzl", "archive_ext")

visibility(["//ocaml/tests"])

VERSION_FILE = "DX_OCAML_VERSION"

WINDOWS_ROOT = "Library"

_DIST_BUILD = """load("@rules_dx//ocaml/private/toolchain:ocaml.bzl", "dx_ocaml_dist")
load("@rules_dx//ocaml/private/rules:import.bzl", "ocaml_import")

package(default_visibility = ["//visibility:public"])

exports_files(glob(["**"]))

dx_ocaml_dist(
    name = "dist",
    emitters = {emitters},
    licenses = {licenses},
    version_file = "{version_file}",
    windows = {windows},
)

ocaml_import(
    name = "unix",
    afiles = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": [
            "lib/ocaml/libunixnat{archive_ext}",
            "lib/ocaml/unix/unix{archive_ext}",
        ],
        "//conditions:default": [],
    }}),
    archive = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": "lib/ocaml/unix/unix.cmxa",
        "//conditions:default": "lib/ocaml/unix/unix.cma",
    }}),
    sigs = glob(["lib/ocaml/unix/*.cmi", "lib/ocaml/unix/*.cmx"]),
)

ocaml_import(
    name = "str",
    afiles = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": [
            "lib/ocaml/libcamlstrnat{archive_ext}",
            "lib/ocaml/str/str{archive_ext}",
        ],
        "//conditions:default": [],
    }}),
    archive = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": "lib/ocaml/str/str.cmxa",
        "//conditions:default": "lib/ocaml/str/str.cma",
    }}),
    sigs = glob(["lib/ocaml/str/*.cmi", "lib/ocaml/str/*.cmx"]),
)

ocaml_import(
    name = "threads",
    afiles = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": [
            "lib/ocaml/libthreadsnat{archive_ext}",
            "lib/ocaml/threads/threads{archive_ext}",
        ],
        "//conditions:default": [],
    }}),
    archive = select({{
        "@rules_dx//ocaml/private/toolchain:emitter_sys": "lib/ocaml/threads/threads.cmxa",
        "//conditions:default": "lib/ocaml/threads/threads.cma",
    }}),
    sigs = glob(["lib/ocaml/threads/*.cmi", "lib/ocaml/threads/*.cmx"]),
    deps = [":unix"],
)
"""

def relative_prefix(path):
    """Returns the path from one file's directory back to the repository root."""
    depth = len(path.split("/")) - 1
    return "/".join([".."] * depth) if depth else "."

def placeholder_files(paths, mode):
    """Returns the files of a conda paths.json that carry a placeholder of one mode."""
    return sorted([
        entry["_path"]
        for entry in paths
        if entry.get("prefix_placeholder") and entry.get("file_mode", "text") == mode
    ])

def softlink_paths(paths):
    """Returns the softlink entries of a conda paths.json."""
    return sorted([entry["_path"] for entry in paths if entry.get("path_type") == "softlink"])

def conda_stem(url):
    """Returns the package file name without its .conda suffix."""
    name = url.split("/")[-1]
    if not name.endswith(".conda"):
        fail("OCaml package " + url + " is not a .conda archive")
    return name[:-len(".conda")]

def decode_packages(pin):
    """Returns the packages of a dist_repo pin."""
    return [struct(**(package | {"archive": struct(**package["archive"])})) for package in json.decode(pin)]

def installed_paths(paths, windows):
    """Returns the entries of a conda paths.json below the package's prefix, which is Library on Windows, with paths relative to it."""
    if not windows:
        return paths
    root = WINDOWS_ROOT + "/"
    return [entry | {"_path": entry["_path"].removeprefix(root)} for entry in paths if entry["_path"].startswith(root)]

def relocated(text, placeholder, path, windows):
    """Returns the text of an installed file with its build prefix replaced by the way back to the repository root."""
    prefixes = [placeholder + "/" + WINDOWS_ROOT, placeholder + "\\" + WINDOWS_ROOT] if windows else [placeholder]
    for prefix in prefixes:
        text = text.replace(prefix, relative_prefix(path))
    return text

def _install_package(rctx, package):
    windows = rctx.attr.windows
    stem = conda_stem(package.archive.urls[0])
    fetch_pinned(rctx, urls = package.archive.urls, download_as = "_conda/" + stem + ".conda", sha256 = package.archive.sha256, canonical_id = " ".join(package.archive.urls))
    rctx.extract("_conda/" + stem + ".conda", output = "_conda/" + stem, type = "zip")
    rctx.extract("_conda/" + stem + "/pkg-" + stem + ".tar.zst", output = ".", strip_prefix = WINDOWS_ROOT if windows else "")
    rctx.extract("_conda/" + stem + "/info-" + stem + ".tar.zst", output = "_conda/" + stem + "/info")
    info = "_conda/" + stem + "/info/info/"
    paths = installed_paths(json.decode(rctx.read(info + "paths.json"))["paths"], windows)
    binary = placeholder_files(paths, "binary")
    if binary != sorted(package.binary_placeholders):
        fail("OCaml package " + package.name + " has unreviewed binary placeholders: " + repr(binary))
    for entry in paths:
        placeholder = entry.get("prefix_placeholder")
        if not placeholder or entry.get("file_mode", "text") != "text":
            continue
        path = entry["_path"]
        rctx.file(path, relocated(rctx.read(path), placeholder, path, windows), executable = path.startswith("bin/"))
    root = str(rctx.path("."))
    for path in softlink_paths(paths):
        target = rctx.path(path).realpath
        real = str(target)
        if not real.startswith(root + "/") or target.is_dir:
            continue
        content = rctx.read(real, watch = "no")
        rctx.delete(path)
        rctx.file(path, content, executable = path.startswith("bin/"))
    missing = [entry["_path"] for entry in paths if not rctx.path(entry["_path"]).exists]
    if missing:
        fail("OCaml package " + package.name + " is missing " + repr(missing) + " after extraction")
    rctx.file(package.license_file, rctx.read(info + "licenses/LICENSE"))

def _dist_impl(rctx):
    packages = decode_packages(rctx.attr.packages)
    for package in packages:
        _install_package(rctx, package)
    rctx.delete("_conda")
    rctx.file(VERSION_FILE, rctx.attr.version + "\n")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _DIST_BUILD.format(
        archive_ext = archive_ext(rctx.attr.windows),
        emitters = repr(rctx.attr.emitters),
        licenses = repr([p.license_file for p in packages]),
        version_file = VERSION_FILE,
        windows = rctx.attr.windows,
    ))
    return rctx.repo_metadata(reproducible = True)

dist_repo = repository_rule(
    implementation = _dist_impl,
    doc = "Installs the pinned conda-forge OCaml packages of one cell.",
    attrs = {
        "emitters": attr.string_list(mandatory = True, doc = "Code emitters the cell's compiler supports."),
        "packages": attr.string(mandatory = True, doc = "JSON of the cell's packages in OCAML_CELLS."),
        "version": attr.string(mandatory = True, doc = "OCaml version of the packages."),
        "windows": attr.bool(doc = "Whether the packages are laid out for Windows."),
    },
)
