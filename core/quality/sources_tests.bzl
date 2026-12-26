"""Tests of the semantic file classes: name matchers, extension lookup and the aspect admission predicates."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "expect_match", "starlark_test", "target_test")
load(":families/core.bzl", "real_typecheck_aspect")
load(":source_libraries.bzl", "shell_name_error")
load(":sources.bzl", "DOCKERFILE_NAME_PATTERNS", "NAMED_SOURCE_CLASSES", "QualitySourcesInfo", "dockerfile_name_error", "helper_admits", "is_dockerfile_name", "is_named_source", "language_helper_admits", "language_source_class", "links_error", "named_source_class_error", "quality_admits", "quality_helper_admits", "single_target", "sources_schema_error", "unregistered_kind", "upstream_source_class")

visibility(["//core/quality/tests"])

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

def _kind(file_label, rule_name, target = "//pkg:subject"):
    return struct(rule = struct(label = Label(target), qualified_kind = struct(file_label = file_label, rule_name = rule_name)))

_ADMITTED_KINDS = [
    _kind(Label("//apple/private/ios:app.bzl"), "_device_app"),
    _kind(Label("//apple/private/ios:app.bzl"), "_simulator_app"),
    _kind(Label("//apple/private/macos:app.bzl"), "_macos_app_check"),
    _kind(Label("//flutter/private:defs.bzl"), "flutter_app"),
    _kind(Label("//core/quality:source_libraries.bzl"), "latex_library"),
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
    _kind(Label("//platforms/tests:subject.bzl"), "_value_forward"),
    _kind(Label("//platforms/tests:subject.bzl"), "_value_upstream"),
    _kind(Label("//platforms/tests:subject.bzl"), "platform_subject"),
]

_UNREGISTERED_KINDS = [
    _kind(Label("//newlang/private:rules.bzl"), "newlang_library"),
    _kind(Label("//core/quality:sources_tests.bzl"), "_subject"),
]

_UNREGISTERED_UPSTREAM = _kind(Label("//newlang/private:rules.bzl"), "newlang_library", "//pkg:lib_upstream")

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
    _kind(Label("//csharp/private:defs.bzl"), "_csharp_library_forward"),
    _kind(Label("//scala/private:defs.bzl"), "_scala_library_forward"),
    _kind(Label("//typescript/private:defs.bzl"), "_typescript_library_forward"),
    _kind(Label("@rules_dotnet//dotnet/private/rules/fsharp:library.bzl"), "fsharp_library"),
    _kind(Label("@rules_java//java/bazel/rules:bazel_java_library.bzl"), "java_library"),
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
                "bundle and quality helper aspects skip rules_dx kinds that no registry lists, and the guard aspect visits them",
                [k.rule.qualified_kind.rule_name for k in _UNREGISTERED_KINDS if quality_admits(k) or quality_helper_admits("rust")(k) or not unregistered_kind(k)],
                [],
            ),
            expect_equal(
                "the guard aspect leaves out registered, inert and other repositories' kinds",
                [k.rule.qualified_kind.rule_name for k in _ADMITTED_KINDS + _INERT_KINDS + _SOURCE_FIXTURE_KINDS + _RUST_KINDS + _CC_INFO_KINDS + _NO_CC_INFO_KINDS if unregistered_kind(k)],
                [],
            ),
            expect_equal(
                "a quality helper visits what its language helper does among the registered and foreign kinds",
                [k.rule.qualified_kind.rule_name for k in _ADMITTED_KINDS + _INERT_KINDS + _RUST_KINDS + _OTHER_LANGUAGE_KINDS if quality_helper_admits("rust")(k) != language_helper_admits("rust")(k)],
                [],
            ),
            expect_equal(
                "a quality helper still visits the upstream target of a forwarder",
                quality_helper_admits("rust")(_UNREGISTERED_UPSTREAM),
                True,
            ),
            expect_equal(
                "docs aspects still visit unregistered kinds",
                [k.rule.qualified_kind.rule_name for k in _UNREGISTERED_KINDS if not language_helper_admits("rust")(k)],
                [],
            ),
            expect_equal(
                "upstream extensions are case sensitive, so C and H are cpp",
                [upstream_source_class(e) for e in ["c", "h", "C", "H"]],
                ["c", "c", "cpp", "cpp"],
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
                "starlark matcher accepts build files and the Starlark extensions",
                [n for n in ["BUILD", "BUILD.bazel", "MODULE.bazel", "WORKSPACE", "a.bzl", "a.star"] if not is_named_source("starlark", n)],
                [],
            ),
            expect_equal(
                "starlark matcher rejects other names",
                [n for n in ["BUILD.in", "a.py", ".bzl", "build"] if is_named_source("starlark", n)],
                [],
            ),
            expect_equal(
                "go_module matcher accepts only go.mod",
                [n for n in ["go.mod", "go.sum", "a.mod"] if is_named_source("go_module", n)],
                ["go.mod"],
            ),
            expect_equal(
                "shell library takes the shell extensions and names without one",
                [n for n in ["a.bash", "a.sh", "pre-commit", "a.zsh", "a.sh.in", ".sh"] if shell_name_error(n) == ""],
                ["a.bash", "a.sh", "pre-commit"],
            ),
            expect_equal(
                "an extension names a language unless the language shares one with another",
                [language_source_class(e) for e in ["css", "graphql", "html", "js", "less", "pl", "py", "scss", "sh", "yaml", "template", "txt"]],
                ["css", "graphql", "html", "javascript", "less", "perl", "python", "scss", "shell", "", "", ""],
            ),
            expect_equal(
                "upstream unknown extension maps to empty",
                [upstream_source_class("txt"), upstream_source_class("")],
                ["", ""],
            ),
        ],
    )

def _link(short_path, is_source = True):
    return struct(is_source = is_source, short_path = short_path)

def links_unit_tests(name):
    """Tests of the check of the links attribute."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "links without markdown sources are rejected",
                links_error("real_source_target //q:docs", [_link("q/doc.proto")], [], "markdown_srcs"),
                "real_source_target //q:docs: links needs markdown_srcs; links are the targets of links in checked markdown, never sources",
            ),
            expect_equal(
                "generated links are rejected",
                links_error("markdown_library //q:docs", [_link("q/README.md"), _link("q/matrix.md", is_source = False)], ["README.md"], "srcs"),
                "markdown_library //q:docs: links holds generated files, which are missing when the source is read on GitHub; link to the page's site URL instead of q/matrix.md",
            ),
            expect_equal(
                "links to source files are accepted, and so are markdown sources without links",
                [
                    links_error("markdown_library //q:docs", [_link("q/README.md")], ["README.md"], "srcs"),
                    links_error("markdown_library //q:docs", [], ["README.md"], "srcs"),
                    links_error("markdown_library //q:docs", [], [], "srcs"),
                ],
                ["", "", ""],
            ),
        ],
    )

def _classes_test(classes):
    def _impl(env, target):
        asserts.equals(
            env,
            classes,
            {name: [f.short_path for f in files.to_list()] for name, files in target[QualitySourcesInfo].direct_sources.items()},
        )

    return target_test(_impl)

_FILE_LIBRARIES = "core/quality/testdata/file_libraries"

_css_classes_test = _classes_test({name: ["%s/clean.%s" % (_FILE_LIBRARIES, name)] for name in ["css", "less", "scss"]})

_graphql_classes_test = _classes_test({"graphql": ["%s/clean.%s" % (_FILE_LIBRARIES, extension) for extension in ["gql", "graphql"]]})

_html_classes_test = _classes_test({"html": ["%s/clean.%s" % (_FILE_LIBRARIES, extension) for extension in ["htm", "html"]]})

_json_classes_test = _classes_test({name: ["%s/clean.%s" % (_FILE_LIBRARIES, name)] for name in ["json", "json5", "jsonc"]})

_workflow_classes_test = _classes_test({
    "github_workflow": [".github/workflows/dx-update.yml"],
    "yaml": [_FILE_LIBRARIES + "/.github/workflows/nested.yaml", ".github/actions/setup-check/action.yml"],
})

def file_class_analysis_tests(name, **kwargs):
    """Tests the class each file library gives its files; only the files of the root workflow folder are workflows."""
    for target, test in {
        "css_clean": _css_classes_test,
        "graphql_clean": _graphql_classes_test,
        "html_clean": _html_classes_test,
        "json_clean": _json_classes_test,
        "workflows": _workflow_classes_test,
    }.items():
        test(
            name = "%s_%s" % (name, target),
            target_under_test = "//%s:%s" % (_FILE_LIBRARIES, target),
            **kwargs,
        )

def _schema_library_test(classes, unchecked = [], owns_outputs = True, other_outputs = []):
    def _impl(env, target):
        sources = target[QualitySourcesInfo].direct_sources
        asserts.equals(env, classes, {name: [f.basename for f in files.to_list()] for name, files in sources.items()})
        if owns_outputs:
            asserts.equals(env, [name for names in classes.values() for name in names] + other_outputs, [f.basename for f in target[DefaultInfo].files.to_list()])
        runs = [a for a in target.actions if a.mnemonic == "DxRealQualityTypecheck"]
        asserts.true(env, len(runs) > 0, "the target is typechecked")
        read = {f.basename: True for run in runs for f in run.inputs.to_list()}
        asserts.true(env, "schema.json" in read, "the typecheck action reads the schema")
        for name in [name for names in classes.values() for name in names]:
            asserts.equals(env, name not in unchecked, name in read, name)
        asserts.equals(env, [], target[OutputGroupInfo].dx_skips.to_list(), "no tool is skipped")

    return target_test(
        _impl,
        config_settings = {
            str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:typecheck_schemas_policy")),
        },
        extra_target_under_test_aspects = [real_typecheck_aspect],
    )

_ansible_library_test = _schema_library_test({"ansible": ["clean.yaml"]})

_api_spec_library_test = _schema_library_test({"api_spec": ["clean.yaml"], "api_spec_ref": ["real_clean.json"]})

_cloudformation_library_test = _schema_library_test({"cloudformation": ["clean.yaml"]})

_github_workflow_test = _schema_library_test({"github_workflow": ["dx-update.yml"]})

_helm_library_test = _schema_library_test({"helm": ["Chart.yaml", "cm.yaml", "values.yaml"]}, other_outputs = ["dep-1.0.0.tgz"], unchecked = ["cm.yaml"])

_javascript_test = _schema_library_test({"javascript": ["settings.js"], "jsonc": ["settings.jsonc"]}, unchecked = ["settings.js"], owns_outputs = False)

_json_library_test = _schema_library_test({"json": ["real_clean.json"], "jsonc": ["real_clean.jsonc"]})

_kubernetes_library_test = _schema_library_test({"kubernetes": ["clean.yaml"]})

_toml_library_test = _schema_library_test({"toml": ["real_clean.toml"]})

_tool_config_test = _schema_library_test({"yaml": ["clean.yaml"]})

_yaml_library_test = _schema_library_test({"yaml": ["clean.yaml"]})

def schema_library_analysis_tests(name, size):
    """Tests that the library and tool config targets are checked with their schemas, which are never sources."""
    _helm_library_test(
        name = name + "_helm",
        size = size,
        target_under_test = "//helm/tests/fixtures/chart:schema_subject",
    )
    for kind in ["with_jsonc", "with_jsonc_bin"]:
        _javascript_test(
            name = "%s_%s" % (name, kind),
            size = size,
            target_under_test = "//javascript/tests:" + kind,
        )
    for language, test in {
        "ansible": _ansible_library_test,
        "api_spec": _api_spec_library_test,
        "cloudformation": _cloudformation_library_test,
        "github_workflow": _github_workflow_test,
        "json": _json_library_test,
        "kubernetes": _kubernetes_library_test,
        "toml": _toml_library_test,
        "tool_config": _tool_config_test,
        "yaml": _yaml_library_test,
    }.items():
        test(
            name = "%s_%s" % (name, language),
            size = size,
            target_under_test = "//core/quality/testdata:%s_schema_subject" % language,
        )
