"""Validators for the hackage deploy rule."""

load(":validate.bzl", "ALNUM", "charset_check")

visibility("private")

hackage_name_error = charset_check("hackage_deploy", "package name", ALNUM + "-", "a non-empty name (for example 'hackage_demo')", "only [A-Za-z0-9-]")

hackage_version_error = charset_check("hackage_deploy", "version", "0123456789.", "a non-empty version (for example '0.1.0')", "only [0-9.]")
