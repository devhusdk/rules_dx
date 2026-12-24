"""Validators for the pub deploy rule."""

load(":validate.bzl", "LOWER_ALNUM", "VERSION_CHARS", "charset_check", "https_url_check")

visibility("private")

PUB_DEFAULT_REGISTRY_URL = "https://pub.dev"

pub_name_error = charset_check("pub_deploy", "package name", LOWER_ALNUM + "_", "a non-empty name (for example 'pub_demo')", "only [a-z0-9_]")

pub_version_error = charset_check("pub_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")

pub_registry_url_error = https_url_check("pub_deploy", "registry_url", "a non-empty https URL (for example '" + PUB_DEFAULT_REGISTRY_URL + "')", "an https URL so publishes never go over plaintext")
