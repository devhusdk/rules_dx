"""Validators for the Bicep registry deploy rule."""

load(":validate.bzl", "ALNUM", "LOWER_ALNUM", "charset_check", "charset_error")

visibility("private")

bicep_registry_host_error = charset_check("bicep_registry_deploy", "registry", ALNUM + ".-:", "a registry host (for example 'example.azurecr.io')", "only [A-Za-z0-9.-:], with no https:// and no path")

bicep_registry_version_error = charset_check("bicep_registry_deploy", "version", ALNUM + "_.-", "a non-empty version (for example '1.0.0')", "only [A-Za-z0-9_.-]")

def bicep_registry_repository_error(value):
    """Returns "" or the message for a value that is not a lowercase module path."""
    error = charset_error("bicep_registry_deploy", "module path", value, LOWER_ALNUM + "._-/", "a non-empty path (for example 'bicep/storage')", "only [a-z0-9._-/]")
    if error != "":
        return error
    if "" in value.split("/"):
        return "bicep_registry_deploy: invalid module path '" + value + "': want no empty segment"
    return ""
