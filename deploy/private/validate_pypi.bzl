"""Validators for the pypi deploy rule."""

load(":validate.bzl", "NAME_CHARS", "charset_check", "https_url_check", "suffix_check")

visibility("private")

PYPI_DEFAULT_REGISTRY_URL = "https://upload.pypi.org/legacy/"

pypi_name_error = charset_check("pypi_deploy", "distribution name", NAME_CHARS, "a non-empty name (for example 'pypi_demo')", "only [A-Za-z0-9._-]")

pypi_registry_url_error = https_url_check("pypi_deploy", "registry_url", "a non-empty https URL (for example '" + PYPI_DEFAULT_REGISTRY_URL + "')", "an https URL so uploads never go over plaintext")

pypi_wheel_error = suffix_check("pypi_deploy", "wheel", ".whl", "a non-empty .whl filename", "a filename ending in .whl")
