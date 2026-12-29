"""The check rules of the ruby_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":ruby.bzl", _RUBY_MEMBER = "MEMBER")

visibility(["//ruby/private"])

RUBY_SOURCE_SPECS = [("ruby", ["gemspec", "rake", "rb", "ru"])]

RUBY_PROGRAM_SPECS = RUBY_SOURCE_SPECS + [("ruby", "")]

_RUBY_MEMBERS = [_RUBY_MEMBER, _TEXT_MEMBER]

_ruby_format_aspect = dx_check_aspect("format", _RUBY_MEMBERS, RUBY_PROGRAM_SPECS)
_ruby_lint_aspect = dx_check_aspect("lint", _RUBY_MEMBERS, RUBY_PROGRAM_SPECS)
_ruby_typecheck_aspect = dx_check_aspect("typecheck", _RUBY_MEMBERS, RUBY_PROGRAM_SPECS)

_ruby_format_check = dx_check_rule("format", _ruby_format_aspect)
_ruby_lint_check = dx_check_rule("lint", _ruby_lint_aspect)
_ruby_typecheck_check = dx_check_rule("typecheck", _ruby_typecheck_aspect)

RUBY_CHECKS = {
    "format": _ruby_format_check,
    "lint": _ruby_lint_check,
    "typecheck": _ruby_typecheck_check,
}
