"""Validators for the luarocks deploy rule."""

load(":validate.bzl", "NAME_CHARS", "VERSION_CHARS", "charset_check")

visibility("private")

luarocks_name_error = charset_check("luarocks_deploy", "package name", NAME_CHARS, "a non-empty name (for example 'luarocks_demo')", "only [A-Za-z0-9._-]")

luarocks_version_error = charset_check("luarocks_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.1.0' or '0.1.0-1')", "only [A-Za-z0-9._-+]")
