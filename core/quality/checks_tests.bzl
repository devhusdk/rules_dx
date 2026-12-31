"""Tests that a check target gives the results of the tools that its members run on its target, and fails for a source that they do not cover."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//ansible/private/quality:ansible.bzl", _ANSIBLE_MEMBER = "MEMBER")
load("//core:failure_test.bzl", "failure_test", "failure_test_rule")
load("//core:wrapper.bzl", "dx_declare_checked")
load("//core/quality/testdata:joined_sources.bzl", "joined_sources")
load("//core/testing:defs.bzl", "target_test")
load("//dockerfile/private/quality:dockerfile.bzl", _DOCKERFILE_MEMBER = "MEMBER")
load("//javascript/private/quality:js.bzl", _JS_MEMBER = "MEMBER")
load("//rust/private/quality:rust.bzl", _RUST_MEMBER = "MEMBER")
load("//terraform/private/quality:terraform.bzl", _TERRAFORM_MEMBER = "MEMBER")
load(":checks.bzl", "dx_check_aspect", "dx_check_aspects", "dx_check_rule", "dx_check_rules")
load(":families/core.bzl", _BIOME_MEMBER = "BIOME_MEMBER", _CORE_MEMBER = "MEMBER")
load(":families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":families/yaml.bzl", _YAML_MEMBER = "MEMBER")

visibility(["//core/quality/..."])

_MEMBERS = [_CORE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER]

_format_check_aspect, _lint_check_aspect, _typecheck_check_aspect = dx_check_aspects(_MEMBERS, ["javascript", "rust", "toml"])
_format_check, _lint_check, _typecheck_check = dx_check_rules([_format_check_aspect, _lint_check_aspect, _typecheck_check_aspect])

_CHECKS = {"format": _format_check, "lint": _lint_check, "typecheck": _typecheck_check}

_text_format_check_aspect = dx_check_aspect("format", [_TEXT_MEMBER], [("text",)])
_text_format_check = dx_check_rule("format", _text_format_check_aspect)

_text_lint_check_aspect = dx_check_aspect("lint", [_TEXT_MEMBER], [("text",)])
_text_lint_check = dx_check_rule("lint", _text_lint_check_aspect)

_js_format_check_aspect = dx_check_aspect("format", [_BIOME_MEMBER, _JS_MEMBER], [("c",), ("javascript",)])
_js_format_check = dx_check_rule("format", _js_format_check_aspect)

_toml_specs_aspect = dx_check_aspect("format", _MEMBERS, [("toml",)])
_toml_specs_check = dx_check_rule("format", _toml_specs_aspect)

_yaml_aspect = dx_check_aspect("format", [_YAML_MEMBER], [("yaml",)])
_yaml_check = dx_check_rule("format", _yaml_aspect)
_ansible_aspect = dx_check_aspect("format", [_ANSIBLE_MEMBER], [("ansible",)])
_ansible_check = dx_check_rule("format", _ansible_aspect)
_yaml_and_ansible_aspect = dx_check_aspect("format", [_ANSIBLE_MEMBER, _YAML_MEMBER], [("ansible",), ("yaml",)])
_yaml_and_ansible_check = dx_check_rule("format", _yaml_and_ansible_aspect)
_terraform_aspect = dx_check_aspect("lint", [_TERRAFORM_MEMBER, _TEXT_MEMBER], [("terraform",)])
_terraform_check = dx_check_rule("lint", _terraform_aspect)
_dockerfile_aspect = dx_check_aspect("lint", [_DOCKERFILE_MEMBER, _TEXT_MEMBER], [("dockerfile",)])
_dockerfile_check = dx_check_rule("lint", _dockerfile_aspect)

_SPLIT_SETTINGS = {str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:shared_policy"))}

_FORMAT_OFF_SETTINGS = {str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:format_off_policy"))}

_default_failure_test = failure_test_rule()
_opted_in_failure_test = failure_test_rule(_SPLIT_SETTINGS)

_SPLIT_FILES = {"ansible": "play.yml", "dockerfile": "Dockerfile", "yaml": "plain.yaml"}

_TERRAFORM_FILE = Label("//core/quality/testdata:matrix/terraform_shared/dep.tf")

_SPLIT_CASES = [
    ("format", "yamlfmt", {"ansible": (_yaml_check, _opted_in_failure_test), "yaml": (_ansible_check, _default_failure_test)}),
    ("lint", "trivy_config", {"dockerfile": (_terraform_check, _default_failure_test), "terraform": (_dockerfile_check, _opted_in_failure_test)}),
]

_GROUPS = ["dx_inputs", "dx_link_requests", "dx_results", "dx_results_unsafe", "dx_skips"]

def _results_test(want, builds_nothing = False, **kwargs):
    """Makes a test of the result files of a target, of its output groups and of whether it builds files of its own."""

    def _check(env, target):
        found = target[OutputGroupInfo] if OutputGroupInfo in target else {}
        results = found["dx_results"].to_list() if "dx_results" in found else []
        asserts.equals(env, want, sorted([f.basename for f in results]))
        asserts.equals(env, _GROUPS, [group for group in _GROUPS if group in found])
        if builds_nothing:
            asserts.equals(env, [], target[DefaultInfo].files.to_list())

    return target_test(_check, **kwargs)

def _validated_impl(ctx):
    stamp = ctx.actions.declare_file(ctx.label.name + ".stamp")
    ctx.actions.write(stamp, "")
    return [OutputGroupInfo(_validation = depset([stamp]))]

_validated = rule(
    implementation = _validated_impl,
    doc = "A target with one validation output.",
)

def _validations_test(want):
    def _check(env, target):
        found = getattr(target[OutputGroupInfo], "_validation", depset()).to_list()
        asserts.equals(env, want, [file.basename for file in found])

    return target_test(_check)

_OWNER = "checks_analysis_owner"
_CRATE = "checks_analysis_crate"
_NO_CLIPPY = "checks_analysis_no_clippy"
_EMBEDS = "checks_analysis_embeds"
_TEST = "checks_analysis_test"
_VALIDATED = "checks_analysis_validated"
_YAMLFMT = "checks_analysis_yamlfmt"
_TOML = "checks_analysis_toml"

_owner_format_test = _results_test([_OWNER + "-real-format-rust.pb"])
_owner_lint_test = _results_test([_OWNER + "-real-lint-rust.pb", _OWNER + "-real-lint-text.pb"], builds_nothing = True)
_owner_typecheck_test = _results_test([_OWNER + "-real-typecheck-rust.pb"])
_no_clippy_test = _results_test([_NO_CLIPPY + "-real-lint-text.pb"])
_embeds_lint_test = _results_test([_EMBEDS + "-real-lint-rust.pb", _EMBEDS + "-real-lint-text.pb"])
_crate_format_test = _results_test([_CRATE + "-real-format-rust.pb"])
_test_format_test = _results_test([_TEST + "-real-format-rust.pb"])
_empty_test = _results_test([])
_split_test = _results_test([_YAMLFMT + "-real-format-ansible.pb", _YAMLFMT + "-real-format-yaml.pb"], config_settings = _SPLIT_SETTINGS)
_toml_format_test = _results_test([_TOML + "-real-format.pb"])
_toml_format_off_test = _results_test([], config_settings = _FORMAT_OFF_SETTINGS)
_toml_format_off_lint_test = _results_test([_TOML + "-real-lint.pb"], config_settings = _FORMAT_OFF_SETTINGS)
_validated_owner_test = _validations_test([_VALIDATED + ".stamp"])
_validated_check_test = _validations_test([])

def checks_analysis_tests(name):
    """Instantiates the tests over one owner of sources, one plain crate with a test, and checks that lack a tool or a class of its sources."""
    sources = ["//core/quality/testdata:plain"]
    if [name + "_owner", name + "_crate"] != [_OWNER, _CRATE]:
        fail("checks_analysis_tests: the expected result files are those of the name checks_analysis")
    dx_declare_checked(joined_sources, name = _OWNER, checks = _CHECKS, tags = ["manual"], targets = ["//core/quality/testdata:fixture_real_rust"])
    joined_sources(name = _NO_CLIPPY, tags = ["manual", "negative-fixture", "no-lint-clippy"], targets = ["//core/quality/testdata:fixture_real_rust"])
    _text_lint_check(name = name + "_no_clippy_check", testonly = True, owner = _NO_CLIPPY, tags = ["manual"], target = ":" + _NO_CLIPPY)
    dx_declare_checked(joined_sources, name = _TOML, checks = _CHECKS, tags = ["manual"], targets = ["//core/quality/testdata:fixture_real_toml"])
    dx_declare_checked(_validated, name = _VALIDATED, checks = _CHECKS, tags = ["manual"])
    dx_declare_checked(rust_library, name = _CRATE, checks = _CHECKS, srcs = sources, edition = "2021", tags = ["manual"])
    dx_declare_checked(rust_library, name = _EMBEDS, checks = _CHECKS, srcs = sources, compile_data = ["//core/quality/testdata:real_clean.js"], edition = "2021", tags = ["manual"])
    dx_declare_checked(rust_test, name = _TEST, checks = _CHECKS, srcs = sources, edition = "2021", tags = ["manual"])
    for case, target in {
        "attributes": "//core/quality/testdata:fixture_unrecognized_js_names",
        "blocked": "//core/quality/testdata:fixture_unrecognized_js_blocked",
        "data": "//core/quality/testdata:fixture_unrecognized_js_data",
        "dependency": "//core/quality/testdata:fixture_packaged_script",
        "empty": "//core/quality/testdata:fixture_real_text",
        "owned": ":" + _OWNER,
        "plain": "//core/quality/testdata:fixture_unrecognized_js",
        "shapes": "//core/quality/testdata:fixture_unrecognized_shapes",
        "upstream": "//core/quality/testdata:fixture_unrecognized_js_upstream",
        "web": "//core/quality/testdata:fixture_unrecognized_web",
    }.items():
        _text_format_check(name = name + "_" + case + "_check", testonly = True, owner = name + "_" + case, tags = ["manual"], target = target)
    _js_format_check(name = name + "_part_check", owner = name + "_part", tags = ["manual"], target = "//core/quality/testdata:fixture_unrecognized_part")
    _toml_specs_check(name = name + "_specs_check", owner = _OWNER, tags = ["manual"], target = ":" + _OWNER)
    failures = {
        "attributes": "the policy selects biome for core/quality/testdata/real_clean.js, core/quality/testdata/real_dirty.js, but no member of the format check runs it",
        "owned": "the policy selects rustfmt for core/quality/testdata/clean.rs, but no member of the format check runs it",
        "part": "the policy selects clang_format for core/quality/testdata/real_clean.c, but no member of the format check runs it",
        "plain": "the policy selects biome for core/quality/testdata/real_dirty.js, but no member of the format check runs it",
        "shapes": "the policy selects biome for core/quality/testdata/real_clean.js, core/quality/testdata/real_clean.jsx, core/quality/testdata/real_clean.ts, core/quality/testdata/real_clean.tsx, core/quality/testdata/real_dirty.js, but no member of the format check runs it",
        "specs": "the policy selects rustfmt for core/quality/testdata/clean.rs, but no member of the format check runs it",
        "web": "the policy selects prettier for core/quality/testdata/real_clean.graphql, core/quality/testdata/real_clean.html, but no member of the format check runs it",
    }
    for class_id, file in _SPLIT_FILES.items():
        write_file(name = name + "_" + class_id + "_file", out = name + "_files/" + file, content = [], tags = ["manual"])
    files = {class_id: ":" + name + "_" + class_id + "_file" for class_id in _SPLIT_FILES}
    paths = {class_id: native.package_name() + "/" + name + "_files/" + file for class_id, file in _SPLIT_FILES.items()}
    paths["terraform"] = _TERRAFORM_FILE.package + "/" + _TERRAFORM_FILE.name
    joined_sources(name = _YAMLFMT, srcs = {files["ansible"]: "ansible", files["yaml"]: "yaml"}, tags = ["manual"])
    joined_sources(name = name + "_trivy_config", srcs = {files["dockerfile"]: "dockerfile", _TERRAFORM_FILE: "terraform"}, tags = ["manual"])
    for kind, tool, checks in _SPLIT_CASES:
        owner = name + "_" + tool
        for class_id, (check, fails) in checks.items():
            check(name = name + "_" + class_id + "_check", owner = owner, tags = ["manual"], target = ":" + owner)
            fails(
                name = name + "_lacks_class_" + class_id,
                size = "small",
                expected_failure_substring = tool + " for " + paths[class_id] + ", but no member of the " + kind + " check runs it",
                target_under_test = ":" + name + "_" + class_id + "_check",
            )
    _yaml_and_ansible_check(name = name + "_split_check", owner = _YAMLFMT, tags = ["manual"], target = ":" + _YAMLFMT)
    cases = {
        "blocked_file": (_empty_test, name + "_blocked_check"),
        "crate_format": (_crate_format_test, _CRATE + ".format"),
        "data_file": (_empty_test, name + "_data_check"),
        "dependency_file": (_empty_test, name + "_dependency_check"),
        "embeds_lint": (_embeds_lint_test, _EMBEDS + ".lint"),
        "empty_kind": (_empty_test, name + "_empty_check"),
        "owner_format": (_owner_format_test, _OWNER + ".format"),
        "owner_lint": (_owner_lint_test, _OWNER + ".lint"),
        "owner_typecheck": (_owner_typecheck_test, _OWNER + ".typecheck"),
        "skipped_tool_without_member": (_no_clippy_test, name + "_no_clippy_check"),
        "split_format": (_split_test, name + "_split_check"),
        "test_format": (_test_format_test, _TEST + ".format"),
        "toml_format": (_toml_format_test, _TOML + ".format"),
        "toml_format_off": (_toml_format_off_test, _TOML + ".format"),
        "toml_format_off_lint": (_toml_format_off_lint_test, _TOML + ".lint"),
        "upstream_file": (_empty_test, name + "_upstream_check"),
        "validated_check": (_validated_check_test, _VALIDATED + ".typecheck"),
        "validated_owner": (_validated_owner_test, _VALIDATED),
    }
    for case, (test, target) in cases.items():
        test(name = name + "_" + case, size = "small", target_under_test = ":" + target)
    for case, problem in failures.items():
        failure_test(name = name + "_lacks_tool_" + case, expected_failure_substring = problem, target = ":" + name + "_" + case + "_check")
    native.test_suite(name = name, tests = [":" + name + "_" + case for case in cases] + [":" + name + "_lacks_tool_" + case for case in failures] + [":" + name + "_lacks_class_" + class_id for class_id in paths])
