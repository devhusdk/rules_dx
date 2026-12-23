"""Validators for the crates deploy rule."""

load(":validate.bzl", "ALNUM", "VERSION_CHARS", "charset_check")

visibility("private")

crates_name_error = charset_check("crates_deploy", "crate name", ALNUM + "_-", "a non-empty name (for example 'crates_demo')", "only [A-Za-z0-9_-]")

crates_version_error = charset_check("crates_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.0.0')", "only [A-Za-z0-9._-+]")
