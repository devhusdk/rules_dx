"""Analysis test for the crates of this repository that a Rust binary links: an edit to one reruns every action that uses the binary."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:rust_common.bzl", "rust_common")

visibility([
    "//core/quality/capture",
    "//core/quality/exec",
    "//core/quality/parse",
    "//core/quality/plan",
    "//core/quality/runner",
    "//core/quality/tools/xml",
])

_SHARED_CRATES = [
    "dx_portable_name",
    "dx_tool_sys",
    "quality_exec_schema",
    "quality_manifest",
    "quality_notebook",
    "quality_worker",
]

QUALITY_EXEC_CRATES = _SHARED_CRATES + ["quality_exec"]

QUALITY_PARSE_CRATES = _SHARED_CRATES + [
    "dx_digest",
    "dx_host",
    "dx_path_core",
    "dx_sarif",
    "quality_adapter",
    "quality_finding",
    "quality_parse",
    "quality_parsers_markup",
    "quality_parsers_scripting",
    "quality_plan_types",
    "quality_preflight",
    "quality_result",
    "quality_xml_check",
    "result_proto",
]

QUALITY_PLAN_CRATES = [
    "dx_host",
    "dx_path_core",
    "dx_tool_sys",
    "quality_commands",
    "quality_exec_schema",
    "quality_manifest",
    "quality_notebook",
    "quality_plan_types",
    "quality_preflight",
    "quality_real_tools",
    "quality_request",
    "quality_runner",
    "quality_worker",
]

QUALITY_RUNNER_CRATES = QUALITY_PARSE_CRATES + QUALITY_PLAN_CRATES + ["quality_upstream_only"]

def _crate_allowlist_impl(ctx):
    """Checks every crate of this repository the binary links is allowed and the required ones are linked."""
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    crates = target[rust_common.dep_info].transitive_crates.to_list()
    names = sorted({crate.name: None for crate in crates if crate.owner.repo_name == target.label.repo_name}.keys())
    extra = [name for name in names if name not in ctx.attr.allowed]
    asserts.equals(env, [], extra, "{} links crates outside its allowlist".format(target.label))
    missing = [name for name in ctx.attr.required if name not in names]
    asserts.equals(env, [], missing, "{} must link these crates: {}".format(target.label, names))
    return analysistest.end(env)

crate_allowlist_test = analysistest.make(
    _crate_allowlist_impl,
    attrs = {
        "allowed": attr.string_list(mandatory = True, doc = "Crates of this repository the binary may link."),
        "required": attr.string_list(mandatory = True, doc = "Crates of this repository the binary must link, so an empty walk cannot pass."),
    },
)
