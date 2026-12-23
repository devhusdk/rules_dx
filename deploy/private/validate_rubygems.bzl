"""Validators for the rubygems deploy rule."""

load(":validate.bzl", "ALNUM", "VERSION_CHARS", "charset_check")

visibility("private")

rubygems_name_error = charset_check("rubygems_deploy", "gem name", ALNUM + "_.-", "a non-empty name (for example 'rubygems_demo')", "only [A-Za-z0-9_.-]")

rubygems_version_error = charset_check("rubygems_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")
