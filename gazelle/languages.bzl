"""Gazelle language packages composed into dispatch."""

visibility(["//cli/prebuilt", "//gazelle/..."])

GAZELLE_LANGUAGES = [
    "ansible",
    "astro",
    "avro",
    "capnproto",
    "cc",
    "csharp",
    "d",
    "dart",
    "elixir",
    "erlang",
    "flatbuffers",
    "fortran",
    "fsharp",
    "go",
    "haskell",
    "java",
    "javascript",
    "julia",
    "kotlin",
    "lua",
    "mdx",
    "ocaml",
    "ownership",
    "perl",
    "php",
    "powershell",
    "protobuf",
    "python",
    "rego",
    "ruby",
    "rust",
    "scala",
    "svelte",
    "swift",
    "thrift",
    "twirl",
    "typescript",
    "vue",
    "zig",
]

GAZELLE_SUPPORT_PACKAGES = [
    "common",
    "dispatch",
    "dotnetplatform",
    "generation_tests",
    "invariants",
    "stdlibgen",
]

def gazelle_languages_test_source(name):
    """Declares the genrule that writes the Go source naming every language package for the dispatch test."""
    lines = ["package dispatch", "", "import (", '\t"github.com/bazelbuild/bazel-gazelle/language"', ""]
    lines += ['\t%s_lang "github.com/devhusdk/rules_dx/gazelle/%s"' % (lang, lang) for lang in GAZELLE_LANGUAGES]
    lines += [")", "", "func composedByName() map[string]func() language.Language {", "\treturn map[string]func() language.Language{"]
    lines += ['\t\t"%s": %s_lang.NewLanguage,' % (lang, lang) for lang in GAZELLE_LANGUAGES]
    lines += ["\t}", "}", ""]
    lines.append("var registeredPackages = []string{%s}" % ", ".join(['"%s"' % lang for lang in GAZELLE_LANGUAGES]))
    lines.append("var supportPackages = []string{%s}" % ", ".join(['"%s"' % pkg for pkg in GAZELLE_SUPPORT_PACKAGES]))
    native.genrule(
        name = name,
        outs = ["all_languages_test.go"],
        cmd = "cat > $@ <<'EOF'\n" + "\n".join(lines) + "\nEOF",
    )
