"""Local-first CPAN publisher for dx deploy."""

load(":single_file.bzl", "single_file_deploy")
load(":validate_cpan.bzl", "cpan_name_error", "cpan_version_error")

visibility("private")

def cpan_deploy(name, dist, package = "", version = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Uploads one distribution tarball to PAUSE after checking its name and version."""
    single_file_deploy(
        name = name,
        build_mode = build_mode,
        file = dist,
        kind = "cpan",
        name_error = cpan_name_error,
        package = package,
        role = "dist",
        sbom = sbom,
        size_budget = size_budget,
        suffix = ".tar.gz",
        tags = tags,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        version = version,
        version_error = cpan_version_error,
        visibility = visibility,
    )
