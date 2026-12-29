"""The consumer fixtures and the test of each."""

load("@dx_consumer_fixtures//:langs.bzl", "CONSUMER_LANGS")
load("//core:native_test.bzl", "native_test")
load("//dx:generate.bzl", "GENERATE_EXCLUDES")
load("//tools/testing/conformance:defs.bzl", "CASE_FILTER")

visibility("private")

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

UNPLANNABLE_CONSUMERS = {
    "android": "needs the Android SDK licence, which only a user accepts",
    "apple": "its targets build on macOS only",
}

# Why: the languages of a group share one server. A language in no group gets a server of its own, which suits one that fetches a lot.
_SHARED_FETCH_GUARDS = [
    ["ansible", "asciidoc", "ocaml"],
    ["api_spec", "dart", "mdx"],
    ["appimage", "powershell", "protobuf"],
    ["astro", "bicep", "kotlin"],
    ["avro", "julia", "thrift"],
    ["capnproto", "fortran", "rego"],
    ["cc", "go", "sql"],
    ["cloudformation", "cuda", "terraform"],
    ["cmake", "perl", "vue"],
    ["csharp", "erlang", "rst"],
    ["d", "dockerfile", "ruby"],
    ["elixir", "javascript", "php"],
    ["flatbuffers", "lua", "zig"],
    ["fsharp", "make", "msix"],
    ["helm", "kubernetes", "qt"],
    ["java", "scala", "typescript"],
    ["python", "rust", "svelte"],
]

_SHARED_FETCH_GUARD_LANGS = [lang for langs in _SHARED_FETCH_GUARDS for lang in langs]

FETCH_GUARDS = _SHARED_FETCH_GUARDS + [
    [lang]
    for lang in CONSUMER_LANGS
    if lang not in _SHARED_FETCH_GUARD_LANGS and lang not in UNPLANNABLE_CONSUMERS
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
    for lang in CONSUMER_LANGS:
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
