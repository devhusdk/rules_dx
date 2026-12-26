"""Real result cases that read the check targets of macros."""

visibility("private")

def _check_target_case(tool, capability, cls, target, path, finding = [], config = "opt_in"):
    """Returns a case that reads the results of a check target; config defaults to the policy that turns on opt-in tools."""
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
    _check_target_case("asciidoctor", "lint", "asciidoc", "asciidoc_clean", "core/quality/testdata/real_clean.adoc", config = "default"),
    _check_target_case("lychee", "lint", "asciidoc", "asciidoc_clean", "core/quality/testdata/real_clean.adoc", config = "default"),
    _check_target_case("lychee", "lint", "rst", "rst_clean", "core/quality/testdata/real_clean.rst", config = "default"),
    _check_target_case("mix_format", "format", "elixir", "//elixir/tests/conformance:loose_dirty_format", "elixir/tests/conformance/loose/mix.exs", config = "shared") | {
        "reported": [
            {"tool": "mix_format", "path": "elixir/tests/conformance/loose/" + name}
            for name in [".formatter.exs", "config/config.exs", "mix.exs"]
        ],
    },
    _check_target_case("opa", "typecheck", "rego", "rego_checks", "rego/tests/conformance/type_dirty.rego", finding = ["unsafe"], config = "default"),
    _check_target_case("prettier", "format", "cloudformation", "cloudformation_schema_subject", "core/quality/testdata/schema_check/clean.yaml", config = "default"),
    _check_target_case("prettier", "format", "dockerfile", "dockerfile_checks", "dockerfile/tests/conformance/clean.Dockerfile", config = "default"),
    _check_target_case("prettier", "format", "helm", "//core/quality/testdata/helm:unformatted_format", "core/quality/testdata/helm/values.yaml", config = "default") | {
        "reported": [{"tool": "prettier", "path": "core/quality/testdata/helm/values.yaml"}],
    },
    _check_target_case("prettier", "format", "html", "//javascript/tests/fixtures/web_app:app_unformatted_format", "javascript/tests/fixtures/web_app/unformatted.html", config = "default") | {
        "reported": [{"tool": "prettier", "path": "javascript/tests/fixtures/web_app/unformatted.html"}],
    },
    _check_target_case("psscriptanalyzer", "format", "powershell", "//powershell/tests/conformance:loose_dirty_format", "powershell/tests/conformance/loose/Start.ps1", config = "shared") | {
        "reported": [
            {"tool": "psscriptanalyzer", "path": "powershell/tests/conformance/loose/" + name}
            for name in ["Settings.psd1", "Start.ps1"]
        ],
    },
]
