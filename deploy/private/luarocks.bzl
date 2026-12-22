"""Local-first LuaRocks publisher for dx deploy."""

load(":single_file.bzl", "single_file_deploy")
load(":validate_luarocks.bzl", "luarocks_name_error", "luarocks_version_error")

visibility("private")

def luarocks_deploy(name, rockspec, package = "", version = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Uploads one rockspec after checking its package and version."""
    single_file_deploy(
        name = name,
        build_mode = build_mode,
        file = rockspec,
        kind = "luarocks",
        name_error = luarocks_name_error,
        package = package,
        role = "rockspec",
        sbom = sbom,
        size_budget = size_budget,
        suffix = ".rockspec",
        tags = tags,
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        version = version,
        version_error = luarocks_version_error,
        visibility = visibility,
    )
