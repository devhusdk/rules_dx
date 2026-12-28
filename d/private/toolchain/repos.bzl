"""LDC cell repository names and the cross cell BUILD files."""

load("//cli/prebuilt:hub.bzl", "archive_pin")
load("//cli/prebuilt:tools.bzl", "ARCHIVES")
load("//core:cell_archive.bzl", "cell_repo")
load("//core:jammy_runtime.bzl", "jammy_packages")
load("//core:seven_zip.bzl", "seven_zip_extractors")
load("@dx_pins_data//:dx_seven_zip.bzl", "DATA")
load(":archives.bzl", "IMPORT_FLAGS", "d_compiler")
load(":pins.bzl", "LDC_CELLS", "LDC_RUNTIME_KEY")

visibility(["//d/tests", "//tools/ci"])

HUB_NAME = "dx_d_toolchains"

def ldc_repository_name(cell):
    """Returns the repository name one qualified cell's LDC is acquired into."""
    return cell_repo(HUB_NAME, cell)

def ldc_release_repository_name(cell):
    """Returns the repository name of the whole LDC release of one cell."""
    return cell_repo("dx_d_ldc_release", cell)

def ldc_runtime_archive(prebuilt, cell):
    """Returns struct(sha256, urls) of the prebuilt files of one cell's release, or None without a pin built from the pinned releases."""
    if prebuilt["tools"].get("ldc_runtime", {}).get("inputs_sha256") != LDC_RUNTIME_KEY:
        return None
    for platform in ARCHIVES["ldc_runtime"].platforms:
        if LDC_CELLS[platform].sha256 == LDC_CELLS[cell].sha256:
            return archive_pin(prebuilt, "ldc_runtime", platform)
    return None

def ldc_runtime(cell):
    """Returns the pinned runtime closure packages one LDC cell needs."""
    return jammy_packages(cell, LDC_CELLS[cell].runtime)

def ldc_pin(cell):
    """Returns the JSON of one LDC cell, its runtime closure and, for a .7z archive, the 7-Zip pins, as ldc_repo reads it."""
    info = LDC_CELLS[cell]
    fields = {field: getattr(info, field) for field in dir(info) if field != "exec_compatible_with"}
    if info.archive.endswith(".7z"):
        fields["seven_zip"] = json.encode(seven_zip_extractors(DATA["cells"]))
    return json.encode(fields | {"runtime": ldc_runtime(cell)})

CROSS_BUILD = """load("@rules_d//d:toolchain.bzl", "d_toolchain")

package(default_visibility = ["//visibility:public"])

d_toolchain(
    name = "toolchain",
    compiler_flags = {compiler_flags},
    d_compiler = {d_compiler},
    druntime = "@{target}//:druntime",
    dub_tool = "@{host}//:dub",
    libphobos = "@{target}//:libphobos",
    linker_flags = [],
)
"""

def cross_build(cross):
    """Renders the BUILD file of one cross cell."""
    target_flags = [flag for flag in LDC_CELLS[cross.target].compiler_flags if not flag.startswith("-mtriple=")]
    return CROSS_BUILD.format(
        compiler_flags = repr(target_flags + ["-mtriple=" + cross.triple] + IMPORT_FLAGS),
        d_compiler = d_compiler("@" + ldc_repository_name(cross.host)),
        host = ldc_repository_name(cross.host),
        target = ldc_repository_name(cross.target),
    )
