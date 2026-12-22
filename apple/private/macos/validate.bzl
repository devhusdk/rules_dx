"""Checks for macOS application declarations."""

load("//apple/private/bundle:validate.bzl", "bundle_id_errors", "bundle_version_errors", "min_os_errors")
load("//apple/private/provisioning:defs.bzl", "XCODE_LINEAGE")
load("//apple/private/provisioning:validate.bzl", "provisioning_version_is_dotted")
load("//core:cells.bzl", "compat_cases", "unsupported")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility(["//apple/tests"])

MACOS_ARCHES = ["arm64"]

MACOS_COMPATIBLE_WITH = select(compat_cases([Label("//core/env:macos_arm64")], "apple"))

MACOS_SELECTION_COMPATIBLE_WITH = select({
    Label("//core/env:" + platform): unsupported("apple")
    for platform in HOST_PLATFORMS
    if PLATFORMS[platform]["os"] == "macos" and not PLATFORMS[platform]["supported"]
} | {"//conditions:default": []})

def macos_default_app():
    """Returns the default macOS application composition."""
    return struct(
        arch = "arm64",
        bundle_id = "",
        entitlements = "",
        entry = "",
        frameworks = [],
        library = "",
        min_os = {},
        plugins = [],
        provisioning_profile = "",
        resources = [],
        srcs = [],
        version = "",
        xcode_version = "",
    )

def macos_plugin_errors(plugins):
    """Returns one error string per empty or repeated plugin."""
    errors = []
    seen = []
    for plugin in plugins:
        if plugin == "":
            errors.append("apple_macos_app: plugin names must not be empty")
        elif plugin in seen:
            errors.append("apple_macos_app: plugin '" + plugin + "' is listed twice")
        seen.append(plugin)
    return errors

def macos_app_errors(config):
    """Returns one error string per rejected field of one macOS app composition."""
    errors = []
    if config.arch not in MACOS_ARCHES:
        errors.append("apple_macos_app: arch '" + config.arch + "' is outside macos: want " + ", ".join(MACOS_ARCHES))
    errors.extend(min_os_errors("apple_macos_app", "macos", "macosx", config.min_os))
    if config.xcode_version != "":
        if not provisioning_version_is_dotted(config.xcode_version):
            errors.append("apple_macos_app: xcode_version '" + config.xcode_version + "' is not a dotted version")
        elif not config.xcode_version.startswith(XCODE_LINEAGE):
            errors.append("apple_macos_app: xcode '" + config.xcode_version + "' is outside " + XCODE_LINEAGE.rstrip("."))
    errors.extend(bundle_id_errors("apple_macos_app", config.bundle_id))
    errors.extend(bundle_version_errors("apple_macos_app", config.version))
    errors.extend(macos_plugin_errors(config.plugins))
    if config.provisioning_profile != "" or config.entitlements != "":
        errors.append("apple_macos_app: building signs ad hoc only; signing is a separate operation")
    if len(config.srcs) == 0 and config.library == "" and config.entry == "":
        errors.append("apple_macos_app: srcs, entry or library is required; pass the native entry point, a Swift @main module or a Rust static library")
    if len(config.srcs) > 0 and config.entry != "":
        errors.append("apple_macos_app: set srcs or entry for the app entry point, not both")
    return errors
