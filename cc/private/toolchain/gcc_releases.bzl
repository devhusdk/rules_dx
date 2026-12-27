"""The GCC release each GCC repository unpacks: the pinned one, or the root module's `cc.gcc` tag."""

load(":gcc_files.bzl", "GCC_UNUSED_FILES", "GPROFNG_FILES")
load(":pins.bzl", "GCC_GLIBC", "GCC_LINUX_AARCH64", "GCC_LINUX_AARCH64_TO_X86_64", "GCC_LINUX_X86_64", "GCC_LINUX_X86_64_TO_AARCH64", "GCC_VERSION")

visibility(["//cc/tests"])

_ARCHES = {"linux_arm64": "aarch64", "linux_x86_64": "x86_64"}

GCC_PLATFORMS = sorted(_ARCHES)

_REPOSITORIES = {
    ("linux_arm64", "linux_arm64"): struct(name = "dx_gcc_linux_aarch64", pin = GCC_LINUX_AARCH64, unused_files = GCC_UNUSED_FILES),
    ("linux_arm64", "linux_x86_64"): struct(name = "dx_gcc_linux_x86_64_cross", pin = GCC_LINUX_AARCH64_TO_X86_64, unused_files = GCC_UNUSED_FILES),
    ("linux_x86_64", "linux_arm64"): struct(name = "dx_gcc_linux_aarch64_cross", pin = GCC_LINUX_X86_64_TO_AARCH64, unused_files = GCC_UNUSED_FILES + GPROFNG_FILES),
    ("linux_x86_64", "linux_x86_64"): struct(name = "dx_gcc_linux_x86_64", pin = GCC_LINUX_X86_64, unused_files = GCC_UNUSED_FILES + GPROFNG_FILES),
}

def gcc_cell(tag):
    """Returns the platforms a `cc.gcc` tag runs on and builds for."""
    return (tag.exec_platform or tag.platform, tag.platform)

def gcc_cell_name(tag):
    """Returns the platforms a `cc.gcc` tag runs on and builds for, as an error message names them."""
    exec_platform, platform = gcc_cell(tag)
    return platform if exec_platform == platform else "{} on {}".format(platform, exec_platform)

def gcc_releases(tags):
    """Returns the GCC release of each GCC repository by repository name."""
    chosen = {gcc_cell(tag): tag for tag in tags}
    releases = {}
    for cell, repository in _REPOSITORIES.items():
        tag = chosen.get(cell)
        releases[repository.name] = struct(
            glibc = "glibc_" + tag.glibc if tag else GCC_GLIBC,
            pin = {"sha256": tag.sha256, "url": tag.url} if tag else repository.pin,
            target_arch = _ARCHES[cell[1]],
            unused_files = [] if tag else repository.unused_files,
            version = tag.version if tag else GCC_VERSION,
        )
    return releases

def gcc_identities(releases):
    """Returns the `.bzl` file that holds the GCC and glibc versions of each GCC repository."""
    return "GCC_IDENTITIES = " + repr({
        name: struct(glibc = release.glibc.removeprefix("glibc_"), version = release.version)
        for name, release in releases.items()
    }) + "\n"
