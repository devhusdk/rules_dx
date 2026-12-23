"""Validators for the octopus deploy rule."""

load(":validate.bzl", "NAME_CHARS", "VERSION_CHARS", "charset_check", "charset_error", "https_url_check", "suffix_check")

visibility("private")

OCTOPUS_DEFAULT_REGISTRY_URL = "https://octopus.example.invalid"

octopus_project_error = charset_check("octopus_deploy", "project", NAME_CHARS, "a non-empty project (for example 'octopus_demo')", "only [A-Za-z0-9._-]")

octopus_channel_error = charset_check("octopus_deploy", "channel", NAME_CHARS, "a non-empty channel (for example 'Default')", "only [A-Za-z0-9._-]")

octopus_version_error = charset_check("octopus_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")

octopus_environment_error = charset_check("octopus_deploy", "environment", NAME_CHARS, "a non-empty environment (for example 'Production')", "only [A-Za-z0-9._-]")

def octopus_space_error(space):
    """Validates one Octopus space name value (empty means the default space)."""
    if space == "":
        return ""
    return charset_error(
        "octopus_deploy",
        "space",
        space,
        NAME_CHARS,
        "a space name (for example 'Default') or empty for the default space",
        "only [A-Za-z0-9._-]",
    )

octopus_registry_url_error = https_url_check("octopus_deploy", "registry_url", "a non-empty https URL (for example '" + OCTOPUS_DEFAULT_REGISTRY_URL + "')", "an https URL so pushes never go over plaintext")

octopus_package_id_error = charset_check("octopus_deploy", "package", NAME_CHARS, "a non-empty package id (for example 'octopus_demo')", "only [A-Za-z0-9._-]")

octopus_package_error = suffix_check("octopus_deploy", "package", ".tar.gz", "a non-empty .tar.gz filename from archive_deploy", "a filename ending in .tar.gz (archive_deploy output)")
