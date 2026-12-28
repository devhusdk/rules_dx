"""Validators for the PowerShell Gallery deploy rule."""

load(":validate.bzl", "ALNUM", "VERSION_CHARS", "charset_check")

visibility("private")

powershell_gallery_name_error = charset_check("powershell_gallery_deploy", "module name", ALNUM + "_.-", "a non-empty name (for example 'DxDemo')", "only [A-Za-z0-9_.-]")

powershell_gallery_version_error = charset_check("powershell_gallery_deploy", "version", VERSION_CHARS, "a non-empty version (for example '1.0.0')", "only [A-Za-z0-9._-+]")
