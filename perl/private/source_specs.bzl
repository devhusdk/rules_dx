"""Quality classes and quality tools of Perl sources."""

visibility(["//perl/private", "//perl/private/quality"])

PERL_QUALITY_TOOLS = ["perlcritic", "perltidy"]

PERL_SOURCE_SPECS = [("perl", ["pl", "pm", "t"])]

PERL_PROGRAM_SPECS = PERL_SOURCE_SPECS + [("perl", "")]
