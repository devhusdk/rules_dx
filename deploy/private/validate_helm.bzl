"""Validators for the helm deploy rule."""

load(":validate.bzl", "VERSION_CHARS", "charset_check")

visibility("private")

helm_version_error = charset_check("helm_chart_deploy", "version", VERSION_CHARS, "the Chart.yaml version (for example '1.2.3')", "only [A-Za-z0-9._+-]")
