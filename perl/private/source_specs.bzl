"""Quality classes and quality tools of Perl sources."""

load("@dx_langs//:langs.bzl", "LANGS")

visibility(["//perl/private", "//perl/private/quality"])

PERL_SOURCE_EXTS = LANGS["perl"]["quality"]["file_extensions"]

PERL_SOURCE_SPECS = [("perl", [ext.removeprefix(".") for ext in PERL_SOURCE_EXTS])]

PERL_PROGRAM_SPECS = PERL_SOURCE_SPECS + [("perl", "")]
