"""The consumer fixtures and the test of each."""

load("//core:native_test.bzl", "native_test")
load("//dx:generate.bzl", "GENERATE_EXCLUDES")
load("//tools/testing/conformance:defs.bzl", "CASE_FILTER")

CONSUMER_FIXTURES = [
    "ansible",
    "android",
    "api_spec",
    "appimage",
    "apple",
    "asciidoc",
    "astro",
    "avro",
    "bicep",
    "capnproto",
    "cc",
    "cloudformation",
    "cmake",
    "csharp",
    "cuda",
    "d",
    "dart",
    "dockerfile",
    "elixir",
    "erlang",
    "flatbuffers",
    "flutter",
    "fortran",
    "fsharp",
    "go",
    "haskell",
    "helm",
    "java",
    "javascript",
    "julia",
    "kotlin",
    "kubernetes",
    "lua",
    "make",
    "mdx",
    "msix",
    "ocaml",
    "perl",
    "php",
    "powershell",
    "python",
    "qt",
    "rego",
    "rst",
    "ruby",
    "rust",
    "scala",
    "sql",
    "svelte",
    "swift",
    "terraform",
    "thrift",
    "typescript",
    "vue",
    "zig",
]

GO_GUARD_LANGS = [
    "go",
    "lua",
    "capnproto",
    "flatbuffers",
    "thrift",
    "api_spec",
    "avro",
]

RUST_GUARD_LANGS = [
    "rust",
    "python",
    "cc",
]

JAVA_GUARD_LANGS = [
    "java",
]

CONSUMER_ROWS = [
    "android",
    "astro",
    "cc",
    "csharp",
    "cuda",
    "d",
    "dart",
    "elixir",
    "erlang",
    "fortran",
    "fsharp",
    "go",
    "haskell",
    "java",
    "javascript",
    "julia",
    "lua",
    "mdx",
    "ocaml",
    "perl",
    "php",
    "powershell",
    "python",
    "ruby",
    "rust",
    "svelte",
    "typescript",
    "vue",
    "zig",
]

def consumer_fixture_tests(name, size):
    """Declares one native_test per consumer fixture over the shared :runner, and a suite of them."""
    tests = []
    for lang in CONSUMER_FIXTURES:
        test = lang + "_consumer_test"
        tests.append(":" + test)
        native_test(
            name = test,
            size = size,
            src = ":runner",
            args = ["--ignored", "--exact", CASE_FILTER],
            data = [
                "pending.txt",
                "//cli/cli:dx",
                "//cli/cli/tests/fake_generate",
                "@dx_gazelle//:gazelle",
                "@dx_consumer_fixtures//:%s.json" % lang,
            ],
            env = {
                "DX_FAKE_GENERATE": "$(rootpath //cli/cli/tests/fake_generate)",
                "DX_GAZELLE_BIN": "$(rootpath @dx_gazelle//:gazelle)",
                "DX_FAKE_GAZELLE_ARGS": " ".join(GENERATE_EXCLUDES),
                "DX_CONSUMER_JSON": "$(rlocationpath @dx_consumer_fixtures//:%s.json)" % lang,
                "DX_CONSUMER_LANG": lang,
                "DX_CONSUMER_PENDING": "$(rootpath pending.txt)",
            },
            tags = ["consumer-row:" + lang] if lang in CONSUMER_ROWS else [],
        )
    native.test_suite(
        name = name,
        tests = tests,
    )
