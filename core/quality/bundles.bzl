"""Re-exports the members and the format, lint and typecheck bundle aspects of --repo_env=DX_QUALITY_SET."""

load("@dx_quality//:bundles.bzl", _format = "format", _lint = "lint", _members = "members", _typecheck = "typecheck")

visibility("public")

format = _format

members = _members

lint = _lint

typecheck = _typecheck
