"""The repository rule that acquires one pinned LDC release plus its native runtime closure."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pin")
load("//core:hub.bzl", "render_select")
load("//core:seven_zip.bzl", "decode_seven_zip", "seven_zip_extract", "seven_zip_fetch")

visibility(["//d/tests"])

CLOSURE_DIR = "dx_closure"

VERSION_FILE = "DX_LDC_VERSION"

CLOSURE_MARKER = CLOSURE_DIR + "/lib/DX_CLOSURE"

SEVEN_ZIP_DIR = "_dx_7zip"

SCRATCH_DIR = "_dx_extract"

ADDON_DIR = "_dx_addon"

IMPORT_FLAGS = ["-I={D_COMPILER_ROOT}/import"]

def ldc_required_paths(cell):
    """Returns the paths one LDC cell's archive must provide."""
    return [cell.ldc, cell.compiler, "etc/ldc2.conf", cell.druntime, cell.phobos]

def ldc_unused(cell, paths):
    """Returns the bin and lib paths of one LDC cell that its BUILD file does not name."""
    used = ldc_required_paths(cell) + [cell.dub]
    return [
        path
        for path in paths
        if path not in used and not (path.endswith(".dll") and path.rpartition("/")[0] + "/*.dll" in cell.data_globs)
    ]

FILEGROUP_DRIVER = """filegroup(
    name = "{name}",
    srcs = ["{ldmd2}"],
    data = {data},
)"""

LAUNCHER_DRIVER = """dx_ldmd2(
    name = "{name}",
    closure_marker = {closure_marker},
    compiler = "{ldmd2}",
    data = {data},
)"""

COMPILER_DIR = "dx_ldc"

LDC_BUILD = """load("@bazel_skylib//rules:copy_file.bzl", "copy_file")
load("@rules_cc//cc:defs.bzl", "cc_import", "cc_library")
load("@rules_d//d:toolchain.bzl", "d_toolchain")
load("@rules_dx//d/private/toolchain:ldc_imports.bzl", "ldc_imports")
load("@rules_dx//d/private/toolchain:ldmd2.bzl", "dx_ldmd2")

package(default_visibility = ["//visibility:public"])

exports_files(["{version_file}"])

_RUNTIME_LINKOPTS = {linkopts}

_CONFIG = glob(["etc/ldc2.conf/**"])

filegroup(
    name = "compiler_files",
    srcs = glob([
{closure_glob}{data_globs}        "import/**",
    ]),
)

cc_import(
    name = "druntime_import",
    linkopts = _RUNTIME_LINKOPTS,
    static_library = "{druntime}",
)

cc_library(
    name = "druntime",
    deps = [":druntime_import"] + {runtime_deps},
)

cc_import(
    name = "libphobos",
    linkopts = _RUNTIME_LINKOPTS,
    static_library = "{phobos}",
)

copy_file(
    name = "ldc2",
    src = "{built_ldc}",
    out = "{compiler_dir}/{ldc}",
    is_executable = True,
)

[
    copy_file(
        name = "{compiler_dir}_" + path,
        src = path,
        out = "{compiler_dir}/" + path,
        is_executable = path == "{compiler}",
    )
    for path in ["{compiler}"] + _CONFIG
]

ldc_imports(
    name = "imports",
    srcs = glob(["import/**"]),
    out = "{compiler_dir}/import",
)

{driver}

{bootstrap_driver}

filegroup(
    name = "dub",
    srcs = ["{dub}"],
)

d_toolchain(
    name = "toolchain",
    compiler_flags = {compiler_flags},
    d_compiler = {d_compiler},
    druntime = ":druntime",
    dub_tool = ":dub",
    libphobos = ":libphobos",
    linker_flags = [],
)
"""

def decode_ldc(pin):
    """Returns the cell ldc_pin encoded."""
    fields = json.decode(pin)
    if fields["addon"]:
        fields["addon"] = struct(**fields["addon"])
    fields["runtime"] = [struct(**package) for package in fields["runtime"]]
    return struct(**fields)

def _extract_7z(rctx, cell):
    """Unpacks a .7z LDC archive with the pinned 7-Zip and drops the scratch archive."""
    seven_zip = seven_zip_fetch(rctx, decode_seven_zip(cell.seven_zip), SEVEN_ZIP_DIR)
    archive = SCRATCH_DIR + "/" + cell.archive
    fetch_pin(rctx, cell, download_as = archive)
    seven_zip_extract(rctx, seven_zip, archive, SCRATCH_DIR + "/out")
    rctx.delete(archive)
    for child in rctx.path(SCRATCH_DIR + "/out/" + cell.strip_prefix).readdir():
        rctx.rename(child, rctx.path(child.basename))
    rctx.delete(SCRATCH_DIR)

def _overlay_addon(rctx, addon):
    """Overlays the kept paths of an LDC addon package onto the repository root."""
    fetch_pin(rctx, addon, output = ADDON_DIR)
    for path in addon.keep:
        rctx.rename(ADDON_DIR + "/" + path, path)
    rctx.delete(ADDON_DIR)

def _bin_and_lib_paths(rctx):
    """Lists the entries of bin and of every lib directory of the release."""
    return [
        directory.basename + "/" + child.basename
        for directory in rctx.path(".").readdir()
        if directory.basename == "bin" or directory.basename.startswith("lib")
        for child in directory.readdir()
    ]

def _ldc_impl(rctx):
    cell = decode_ldc(rctx.attr.pin)
    if cell.archive.endswith(".7z"):
        _extract_7z(rctx, cell)
    else:
        fetch_pin(rctx, cell, strip_prefix = cell.strip_prefix)
    if cell.addon:
        _overlay_addon(rctx, cell.addon)
    for path in ldc_required_paths(cell):
        if not rctx.path(path).exists:
            fail("LDC archive " + cell.archive + " has no " + path)
    for path in ldc_unused(cell, _bin_and_lib_paths(rctx)):
        rctx.delete(path)
    deb_closure(rctx, lambda package: package.urls, cell.runtime, CLOSURE_DIR)
    if cell.wrapper and cell.runtime:
        rctx.file(CLOSURE_MARKER, "")
    rctx.file(VERSION_FILE, rctx.attr.version + "\n")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", ldc_build(cell))
    return rctx.repo_metadata(reproducible = True)

def d_compiler(repo):
    """Renders the d_compiler of a toolchain on the host whose LDC is in repo: ours, or upstream's to build ours."""
    return render_select([(str(Label("//d/private/settings:bootstrapping")), repo + "//:bootstrap_dmd")], repo + "//:dmd")

def _driver(cell, name, ldmd2, data):
    """Renders the target that runs ldmd2, which starts the ldc2 beside it."""
    return (LAUNCHER_DRIVER if cell.wrapper else FILEGROUP_DRIVER).format(
        name = name,
        closure_marker = repr(CLOSURE_MARKER) if cell.runtime else "None",
        data = data,
        ldmd2 = ldmd2,
    )

def ldc_build(cell):
    """Renders the BUILD file of one LDC cell."""
    return LDC_BUILD.format(
        bootstrap_driver = _driver(cell, "bootstrap_dmd", cell.compiler, '["{}", ":compiler_files"] + _CONFIG'.format(cell.ldc)),
        driver = _driver(cell, "dmd", COMPILER_DIR + "/" + cell.compiler, '[":ldc2", ":imports", ":compiler_files"] + ["{}/" + path for path in _CONFIG]'.format(COMPILER_DIR)),
        built_ldc = Label("@dx_prebuilt//:ldc2"),
        closure_glob = '        "' + CLOSURE_DIR + '/lib/**",\n' if cell.runtime else "",
        compiler = cell.compiler,
        compiler_dir = COMPILER_DIR,
        compiler_flags = repr(cell.compiler_flags + IMPORT_FLAGS),
        data_globs = "".join(['        "' + glob + '",\n' for glob in cell.data_globs]),
        d_compiler = d_compiler(""),
        druntime = cell.druntime,
        dub = cell.dub,
        ldc = cell.ldc,
        linkopts = repr(cell.linkopts),
        phobos = cell.phobos,
        runtime_deps = repr([str(Label(dep)) for dep in cell.runtime_deps]),
        version_file = VERSION_FILE,
    )

ldc_repo = repository_rule(
    implementation = _ldc_impl,
    doc = "Acquires one pinned LDC release plus its native runtime closure.",
    attrs = {
        "pin": attr.string(mandatory = True, doc = "JSON of the host cell, from ldc_pin."),
        "version": attr.string(mandatory = True, doc = "LDC version of the release."),
    },
)
