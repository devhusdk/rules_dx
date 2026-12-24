"""Validators for the conan deploy rule."""

load(":validate.bzl", "LOWER_ALNUM", "VERSION_CHARS", "charset_check", "https_url_check")

visibility("private")

conan_name_error = charset_check("conan_deploy", "package name", LOWER_ALNUM + "_.-", "a non-empty name (for example 'conan_demo')", "only [a-z0-9_.-]")

conan_version_error = charset_check("conan_deploy", "version", VERSION_CHARS, "a non-empty version (for example '0.1.0')", "only [A-Za-z0-9._-+]")

conan_remote_error = charset_check("conan_deploy", "remote", LOWER_ALNUM + "_-", "a non-empty remote name (for example 'center')", "only [a-z0-9_-]")

conan_remote_url_error = https_url_check("conan_deploy", "remote_url", "an https:// URL", "an https:// URL")
