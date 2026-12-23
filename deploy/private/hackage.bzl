"""Local-first Hackage publisher for dx deploy."""

load(":single_file.bzl", "single_file_deploy")
load(":validate_hackage.bzl", "hackage_name_error", "hackage_version_error")

visibility("private")

def hackage_deploy(name, sdist, package = "", version = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Uploads one cabal sdist after checking its .cabal name and version."""
    single_file_deploy(
        name = name,
        build_mode = build_mode,
        file = sdist,
        kind = "hackage",
        name_error = hackage_name_error,
        package = package,
        role = "sdist",
        sbom = sbom,
        size_budget = size_budget,
        suffix = ".tar.gz",
        tags = tags,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        version = version,
        version_error = hackage_version_error,
        visibility = visibility,
    )
