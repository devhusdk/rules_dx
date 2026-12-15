"""Re-exports the format, lint, typecheck and check bundle aspects of --repo_env=DX_QUALITY_SET."""

load("@dx_quality//:bundles.bzl", _check = "check", _check_format_lint = "check_format_lint", _check_format_typecheck = "check_format_typecheck", _check_lint_typecheck = "check_lint_typecheck", _format = "format", _lint = "lint", _typecheck = "typecheck")

visibility("public")

format = _format

lint = _lint

typecheck = _typecheck

check = _check

check_format_lint = _check_format_lint

check_format_typecheck = _check_format_typecheck

check_lint_typecheck = _check_lint_typecheck
