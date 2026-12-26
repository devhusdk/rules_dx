"""Real result cases that read the check targets of macros, for tools that are off by default."""

visibility("private")

def _check_target_case(tool, capability, cls, target, path, finding = [], config = "opt_in"):
    """Returns a case that reads the results of a check target, for a tool that is off by default."""
    return {
        "name": "real_result_%s_%s_check_target" % (tool, cls),
        "target": target if ":" in target else ":%s.%s" % (target, capability),
        "config": config,
        "tool": tool,
        "capability": capability,
        "class": cls,
        "contains": [tool, path] + finding,
        "absent": ["Fatal error"],
    }

CHECK_TARGET_CASES = [
    _check_target_case("asciidoctor", "lint", "asciidoc", "asciidoc_clean", "core/quality/testdata/real_clean.adoc", config = "shared"),
    _check_target_case("lychee", "lint", "asciidoc", "asciidoc_clean", "core/quality/testdata/real_clean.adoc"),
    _check_target_case("lychee", "lint", "rst", "rst_clean", "core/quality/testdata/real_clean.rst"),
    _check_target_case("opa", "typecheck", "rego", "rego_checks", "rego/tests/conformance/type_dirty.rego", finding = ["unsafe"], config = "shared"),
    _check_target_case("prettier", "format", "cloudformation", "cloudformation_schema_subject", "core/quality/testdata/schema_check/clean.yaml"),
    _check_target_case("prettier", "format", "dockerfile", "dockerfile_checks", "dockerfile/tests/conformance/clean.Dockerfile"),
    _check_target_case("prettier", "format", "helm", "//core/quality/testdata/helm:unformatted_format", "core/quality/testdata/helm/values.yaml") | {
        "reported": [{"tool": "prettier", "path": "core/quality/testdata/helm/values.yaml"}],
    },
    _check_target_case("prettier", "format", "html", "//javascript/tests/fixtures/web_app:app_unformatted_format", "javascript/tests/fixtures/web_app/unformatted.html", config = "shared") | {
        "reported": [{"tool": "prettier", "path": "javascript/tests/fixtures/web_app/unformatted.html"}],
    },
]
