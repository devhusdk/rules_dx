"""Versioned semantic-class registry tests (freeze)."""

load("//core/private/testing:defs.bzl", "expect_equal", "expect_match", "starlark_test")
load(":sources.bzl", "DOCKERFILE_NAME_PATTERNS", "NAMED_SOURCE_CLASSES", "dockerfile_name_error", "helper_admits", "is_dockerfile_name", "is_known_semantic_class", "is_named_source", "language_helper_admits", "named_source_class_error", "path_source_class", "quality_admits", "single_target", "sources_schema_error", "upstream_source_class")

visibility(["//core/quality/tests"])

FROZEN_SEMANTIC_FILE_CLASSES = [
    "julia",
    "text",
    "c",
    "capnp",
    "thrift",
    "avro",
    "cpp",
    "cuda",
    "csharp",
    "fsharp",
    "powershell",
    "css",
    "less",
    "scss",
    "dockerfile",
    "make",
    "cmake",
    "javascript",
    "jsx",
    "typescript",
    "tsx",
    "vue",
    "svelte",
    "astro",
    "mdx",
    "graphql",
    "html",
    "html_template",
    "json",
    "json5",
    "jsonc",
    "markdown",
    "toml",
    "xml",
    "yaml",
    "github_workflow",
    "ansible",
    "api_spec",
    "api_spec_ref",
    "java",
    "kotlin",
    "scala",
    "python",
    "python_stub",
    "jupyter",
    "bicep",
    "cue",
    "dart",
    "elixir",
    "erlang",
    "flatbuffers",
    "fortran",
    "gherkin",
    "go",
    "haskell",
    "jsonnet",
    "lua",
    "ocaml",
    "perl",
    "php",
    "pkl",
    "protobuf",
    "qml",
    "ruby",
    "rust",
    "shell",
    "sql",
    "starlark",
    "terraform",
    "go_module",
]

_DOCKERFILE_ACCEPTED = [
    "Dockerfile",
    "Containerfile",
    "Dockerfile.dev",
    "Dockerfile.prebuilt",
    "Containerfile.ci",
    "app.Dockerfile",
    "app.dockerfile",
    "app.Containerfile",
    "app.containerfile",
]

_DOCKERFILE_REJECTED = [
    "Dockerfile.dockerignore",
    "app.dockerignore",
    ".dockerignore",
    "Dockerfile-dev",
    "dockerfile",
    "Dockerfile.",
    ".Dockerfile",
    "Dockerfiles",
    "README.md",
]

_MAKE_ACCEPTED = ["Makefile", "makefile", "GNUmakefile", "rules.mk", "b.mk"]

_MAKE_REJECTED = ["Makefile.am", "Makefile.in", "x.mak", ".mk", "MAKEFILE", "GNUMakefile", "README.md"]

_CMAKE_ACCEPTED = ["CMakeLists.txt", "helpers.cmake", "FindFoo.cmake"]

_CMAKE_REJECTED = ["CMakeLists.txt.in", "config.cmake.in", "cmakelists.txt", "CMakeCache.txt", ".cmake", "CMakeLists.TXT", "README.md"]

def _kind(file_label, rule_name):
    return struct(rule = struct(qualified_kind = struct(file_label = file_label, rule_name = rule_name)))

_ADMITTED_KINDS = [
    _kind(Label("//apple/private/ios:app.bzl"), "_device_app"),
    _kind(Label("//apple/private/ios:app.bzl"), "_simulator_app"),
    _kind(Label("//apple/private/macos:app.bzl"), "_macos_app_check"),
    _kind(Label("@rules_cc//cc/private/rules_impl:cc_import.bzl"), "cc_import"),
    _kind(Label("@rules_cc//cc/private/rules_impl:objc_import.bzl"), "objc_import"),
    _kind(Label("//erlang/private:defs.bzl"), "_escript_binary"),
    _kind(Label("@@consumer+//build:forward.bzl"), "my_cc_forward"),
    _kind(Label("@@consumer+//build:forward.bzl"), "cross_lint_test"),
    _kind(Label("@@rules_haskell+//haskell:defs.bzl"), "_haskell_library_renamed"),
    _kind(None, "alias"),
    _kind(None, "label_flag"),
]

_INERT_KINDS = [
    _kind(None, "filegroup"),
    _kind(None, "genrule"),
    _kind(Label("//rust/private/quality:lint_test.bzl"), "cross_lint_test"),
    _kind(Label("//core:native_test.bzl"), "native_test"),
    _kind(Label("//cc/tests:identity_subject.bzl"), "cc_toolchain_identity_subject"),
    _kind(Label("//core/quality:policy_subject.bzl"), "policy_subject"),
    _kind(Label("//deploy/private:github.bzl"), "_github_config"),
    _kind(Label("//erlang/tests:escript_tool_tests.bzl"), "_tool_subject"),
    _kind(Label("//julia/private/runtime:defs.bzl"), "julia_shipped_libs"),
    _kind(Label("//patches/with_cfg:fixed_values_tests.bzl"), "_plain"),
    _kind(Label("//platforms/tests:subject.bzl"), "moved_subject"),
    _kind(Label("//platforms/tests:subject.bzl"), "platform_subject"),
]

_SOURCE_FIXTURE_KINDS = [
    _kind(Label("//core/quality:fixtures.bzl"), "_real_source_target"),
]

_RUST_KINDS = [
    _kind(Label("@rules_rust//rust/private:rust.bzl"), "rust_library"),
    _kind(Label("//rust/private:defs.bzl"), "_rust_forward_test"),
    _kind(Label("//rust/private:upstream.bzl"), "rust_test"),
]

_CC_INFO_KINDS = [
    _kind(Label("@rules_go//go/private/rules:binary.bzl"), "go_binary"),
    _kind(Label("//go/private:defs.bzl"), "_go_binary_forward"),
    _kind(Label("@rules_rust//rust/private:rust.bzl"), "rust_static_library"),
]

_NO_CC_INFO_KINDS = [
    _kind(Label("@rules_go//go/private/rules:library.bzl"), "go_library"),
    _kind(Label("@rules_kotlin//kotlin/internal/jvm:kt_jvm_library.bzl"), "kt_jvm_library"),
    _kind(Label("//typescript/private:defs.bzl"), "_typescript_library_forward"),
    _kind(Label("@rules_py//py/private:py_library.bzl"), "py_library"),
]

_OTHER_LANGUAGE_KINDS = [_kind(Label("@rules_cc//cc/private/rules_impl:cc_library.bzl"), "cc_library")] + _NO_CC_INFO_KINDS

def sources_registry_tests(name):
    starlark_test(
        name = name,
        mode = "load",
        checks = [
            expect_equal("an unset transitioned attribute has no target", single_target([]), None),
            expect_equal("an unset attribute has no target", single_target(None), None),
            expect_equal(
                "sources registry schema validates",
                sources_schema_error(),
                "",
            ),
            expect_equal(
                "frozen core IDs stay known (additions need no allowlist edit)",
                [c for c in FROZEN_SEMANTIC_FILE_CLASSES if not is_known_semantic_class(c)],
                [],
            ),
            expect_equal("kubernetes class is known", is_known_semantic_class("kubernetes"), True),
            expect_equal("helm class is known", is_known_semantic_class("helm"), True),
            expect_equal("cloudformation class is known", is_known_semantic_class("cloudformation"), True),
            expect_equal("bicep class is known", is_known_semantic_class("bicep"), True),
            expect_equal(
                "helper aspects visit every rule kind not known to own no sources",
                [k.rule.qualified_kind.rule_name for k in _ADMITTED_KINDS if not helper_admits(k)],
                [],
            ),
            expect_equal(
                "helper aspects skip native and harness kinds that own no sources",
                [k.rule.qualified_kind.rule_name for k in _INERT_KINDS + _SOURCE_FIXTURE_KINDS if helper_admits(k)],
                [],
            ),
            expect_equal(
                "a language helper visits its own language's rule kinds and every kind of no known language",
                [k.rule.qualified_kind.rule_name for k in _RUST_KINDS + _ADMITTED_KINDS if not language_helper_admits("rust")(k)],
                [],
            ),
            expect_equal(
                "a language helper skips rule kinds that only another language's rules define",
                [k.rule.qualified_kind.rule_name for k in _OTHER_LANGUAGE_KINDS if language_helper_admits("rust")(k)] +
                [k.rule.qualified_kind.rule_name for k in _RUST_KINDS if language_helper_admits("jvm")(k)] +
                [k.rule.qualified_kind.rule_name for k in _NO_CC_INFO_KINDS if language_helper_admits("cc")(k)],
                [],
            ),
            expect_equal(
                "a cc helper visits other languages' rule kinds that may return CcInfo, such as a c-archive go_binary",
                [k.rule.qualified_kind.rule_name for k in _CC_INFO_KINDS if not language_helper_admits("cc")(k)],
                [],
            ),
            expect_equal(
                "a kind that may return CcInfo still skips helpers of languages it cannot carry",
                [k.rule.qualified_kind.rule_name for k in _CC_INFO_KINDS if language_helper_admits("jvm")(k)],
                [],
            ),
            expect_equal(
                "a language helper skips native and harness kinds that own no sources",
                [k.rule.qualified_kind.rule_name for k in _INERT_KINDS + _SOURCE_FIXTURE_KINDS if language_helper_admits("rust")(k)],
                [],
            ),
            expect_equal(
                "bundle aspects visit every rule kind that may carry sources",
                [k.rule.qualified_kind.rule_name for k in _ADMITTED_KINDS + _SOURCE_FIXTURE_KINDS if not quality_admits(k)],
                [],
            ),
            expect_equal(
                "bundle aspects skip native and harness kinds that carry no sources",
                [k.rule.qualified_kind.rule_name for k in _INERT_KINDS if quality_admits(k)],
                [],
            ),
            expect_equal(
                "upstream rust extension maps to rust",
                upstream_source_class("rs"),
                "rust",
            ),
            expect_equal(
                "upstream c and h extensions map to c",
                [upstream_source_class("c"), upstream_source_class("h")],
                ["c", "c"],
            ),
            expect_equal(
                "upstream cxx extensions map to cpp",
                [upstream_source_class("cc"), upstream_source_class("cpp"), upstream_source_class("cxx"), upstream_source_class("hh"), upstream_source_class("hpp"), upstream_source_class("hxx")],
                ["cpp", "cpp", "cpp", "cpp", "cpp", "cpp"],
            ),
            expect_equal(
                "upstream extra cxx extensions map to cpp and c stays c",
                [upstream_source_class(e) for e in ["ipp", "inl", "tcc", "inc", "h++", "c++", "C", "H", "c"]],
                ["cpp", "cpp", "cpp", "cpp", "cpp", "cpp", "cpp", "cpp", "c"],
            ),
            expect_equal(
                "upstream java and kt extensions map to java and kotlin",
                [upstream_source_class("java"), upstream_source_class("kt")],
                ["java", "kotlin"],
            ),
            expect_equal(
                "upstream cuda extensions map to cuda",
                [upstream_source_class("cu"), upstream_source_class("cuh")],
                ["cuda", "cuda"],
            ),
            expect_equal(
                "upstream m and mm map to objc and objcpp while h stays c",
                [upstream_source_class("m"), upstream_source_class("mm"), upstream_source_class("h")],
                ["objc", "objcpp", "c"],
            ),
            expect_equal(
                "upstream proto extension maps to protobuf",
                upstream_source_class("proto"),
                "protobuf",
            ),
            expect_equal(
                "Dockerfile matcher accepts every documented name by basename",
                [n for n in _DOCKERFILE_ACCEPTED if not is_dockerfile_name(n)],
                [],
            ),
            expect_equal(
                "Dockerfile matcher rejects ignore files and near misses",
                [n for n in _DOCKERFILE_REJECTED if is_dockerfile_name(n)],
                [],
            ),
            expect_equal(
                "Dockerfile name error lists the accepted patterns",
                [dockerfile_name_error("Dockerfile.dev"), dockerfile_name_error("Dockerfile-dev")],
                ["", "'Dockerfile-dev' is not a Dockerfile name; accepted names: " + ", ".join(DOCKERFILE_NAME_PATTERNS)],
            ),
            expect_equal(
                "named source classes cover cmake, dockerfile, helm and make",
                [c for c in ["cmake", "dockerfile", "helm", "make"] if c not in NAMED_SOURCE_CLASSES],
                [],
            ),
            expect_equal(
                "dockerfile named source uses the Dockerfile matcher",
                [named_source_class_error("dockerfile", "Dockerfile.dev"), is_named_source("dockerfile", "Dockerfile.dev"), named_source_class_error("dockerfile", "Dockerfile-dev")],
                ["", True, dockerfile_name_error("Dockerfile-dev")],
            ),
            expect_equal(
                "make matcher accepts Makefile, makefile, GNUmakefile and *.mk",
                [n for n in _MAKE_ACCEPTED if not is_named_source("make", n)],
                [],
            ),
            expect_equal(
                "make matcher rejects autotools inputs, .mak and case variants",
                [n for n in _MAKE_REJECTED if is_named_source("make", n)],
                [],
            ),
            expect_equal(
                "make name error is empty for an accepted name",
                named_source_class_error("make", "Makefile"),
                "",
            ),
            expect_match(
                "make name error names the rejected file",
                named_source_class_error("make", "Makefile.in"),
                "'Makefile.in' is not a make file name",
            ),
            expect_equal(
                "cmake matcher accepts CMakeLists.txt and *.cmake",
                [n for n in _CMAKE_ACCEPTED if not is_named_source("cmake", n)],
                [],
            ),
            expect_equal(
                "cmake matcher rejects .in templates, the cache and case variants",
                [n for n in _CMAKE_REJECTED if is_named_source("cmake", n)],
                [],
            ),
            expect_equal(
                "cmake name error is empty for an accepted name",
                named_source_class_error("cmake", "CMakeLists.txt"),
                "",
            ),
            expect_match(
                "cmake name error names the rejected file",
                named_source_class_error("cmake", "CMakeLists.txt.in"),
                "'CMakeLists.txt.in' is not a cmake file name",
            ),
            expect_equal(
                "workflow files match by path and other yaml stays yaml",
                [
                    path_source_class(".github/workflows/ci.yml"),
                    path_source_class(".github/workflows/release.yaml"),
                    path_source_class(".github/workflows/.yml"),
                    path_source_class(".github/workflows/sub/ci.yml"),
                    path_source_class(".github/dependabot.yml"),
                    path_source_class("x/.github/workflows/ci.yml"),
                    path_source_class(".github/workflows/ci.json"),
                ],
                ["github_workflow", "github_workflow", "", "github_workflow", "", "", ""],
            ),
            expect_equal(
                "upstream unknown extension maps to empty",
                [upstream_source_class("py"), upstream_source_class("")],
                ["", ""],
            ),
        ],
    )
