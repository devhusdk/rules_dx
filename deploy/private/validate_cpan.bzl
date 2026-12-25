"""Validators for the cpan deploy rule."""

load(":validate.bzl", "ALNUM", "charset_check")

visibility("private")

cpan_name_error = charset_check("cpan_deploy", "package name", ALNUM + "-", "a non-empty name (for example 'Cpan-Demo')", "only [A-Za-z0-9-]")

cpan_version_error = charset_check("cpan_deploy", "version", "0123456789._", "a non-empty version (for example '0.01')", "only [0-9._]")
