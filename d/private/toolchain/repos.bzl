"""LDC cell repository names and the cross cell BUILD files."""

load("//core:cell_archive.bzl", "cell_repo")
load(":pins.bzl", "LDC_CELLS")

visibility(["//tools/ci"])

HUB_NAME = "dx_d_toolchains"

def ldc_repository_name(cell):
    """Returns the repository name one qualified cell's LDC is acquired into."""
    return cell_repo(HUB_NAME, cell)

CROSS_BUILD = """load("@rules_d//d:toolchain.bzl", "d_toolchain")

package(default_visibility = ["//visibility:public"])

d_toolchain(
    name = "toolchain",
    compiler_flags = {compiler_flags},
    d_compiler = "@{host}//:dmd",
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
        compiler_flags = repr(target_flags + ["-mtriple=" + cross.triple]),
        host = ldc_repository_name(cross.host),
        target = ldc_repository_name(cross.target),
    )
