"""Validators for the nuget deploy rule."""

load(":validate.bzl", "NAME_CHARS", "VERSION_CHARS", "charset_check", "https_url_check", "suffix_check")

visibility("private")

NUGET_DEFAULT_REGISTRY_URL = "https://api.nuget.org/v3/index.json"

nuget_id_error = charset_check("nuget_deploy", "package id", NAME_CHARS, "a non-empty id (for example 'nuget_demo')", "only [A-Za-z0-9._-]")

nuget_version_error = charset_check("nuget_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")

nuget_nupkg_error = suffix_check("nuget_deploy", "nupkg", ".nupkg", "a non-empty .nupkg filename", "a filename ending in .nupkg")

nuget_registry_url_error = https_url_check("nuget_deploy", "registry_url", "a non-empty https URL (for example '" + NUGET_DEFAULT_REGISTRY_URL + "')", "an https URL so pushes never go over plaintext")
