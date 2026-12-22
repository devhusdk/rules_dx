"""Test-only rule that exposes the clang-tidy logs of a C/C++ library."""

load("@rules_dx//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "clang_syntax_aspect")

visibility("private")

def _tidy_logs_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.dep[ClangSyntaxInfo].tidy_diagnostics))]

tidy_logs = rule(
    implementation = _tidy_logs_impl,
    attrs = {"dep": attr.label(aspects = [clang_syntax_aspect], mandatory = True)},
)
