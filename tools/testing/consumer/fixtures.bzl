"""The consumer fixtures and the test of each."""

load("//core:native_test.bzl", "native_test")
load("//dx:generate.bzl", "GENERATE_EXCLUDES")
load("//tools/testing/conformance:defs.bzl", "CASE_FILTER")

visibility("private")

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
    "protobuf",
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

STARTER_TESTS = [
    "@dx_api_fixtures//ocaml/tests/consumer/test:greet_test",
]

GO_GUARD_LANGS = [
    "go",
    "lua",
    "capnproto",
    "flatbuffers",
    "thrift",
    "api_spec",
    "protobuf",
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

WITHOUT_CC_LANGS = [
    "erlang",
    "go",
    "java",
    "kotlin",
    "ruby",
    "scala",
    "zig",
]

ON_DEMAND_LANGS = [
    "java",
    "kotlin",
    "csharp",
    "fsharp",
    "scala",
]

TOOLCHAIN_LIBRARY_LANGS = [
    "haskell",
    "ocaml",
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

FAKE_GENERATE_DATA = [
    "//cli/cli:dx",
    "//cli/cli/tests/fake_generate",
    "@dx_gazelle//:gazelle",
]

FAKE_GENERATE_ENV = {
    "DX_FAKE_GAZELLE_ARGS": " ".join(GENERATE_EXCLUDES),
    "DX_FAKE_GENERATE": "$(rootpath //cli/cli/tests/fake_generate)",
    "DX_GAZELLE_BIN": "$(rootpath @dx_gazelle//:gazelle)",
}

def consumer_fixture_tests(name, size):
    """Declares one native_test per consumer fixture over the shared :runner, and a suite of them and the starter tests."""
    tests = []
    for lang in CONSUMER_FIXTURES:
        test = lang + "_consumer_test"
        tests.append(":" + test)
        native_test(
            name = test,
            size = size,
            src = ":runner",
            args = ["--ignored", "--exact", CASE_FILTER],
            data = FAKE_GENERATE_DATA + [
                "consumer_module.tmpl",
                "@dx_consumer_fixtures//:%s.json" % lang,
            ],
            env = FAKE_GENERATE_ENV | {
                "DX_CONSUMER_JSON": "$(rlocationpath @dx_consumer_fixtures//:%s.json)" % lang,
                "DX_CONSUMER_LANG": lang,
                "DX_CONSUMER_MODULE": "$(rootpath consumer_module.tmpl)",
                "DX_CONSUMER_MODULE_RUNFILE": "$(rlocationpath consumer_module.tmpl)",
            },
            tags = ["consumer-row:" + lang] if lang in CONSUMER_ROWS else [],
        )
    native.test_suite(
        name = name,
        tests = tests + STARTER_TESTS,
    )
