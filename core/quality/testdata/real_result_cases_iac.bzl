"""Real-result cases for infrastructure-as-code and container tools."""

load(":real_result_case_kinds.bzl", "split_case")

visibility("private")

def _iac_dirty_case(tool, cls, package, target, contains, config = "default", windows_x86_64 = True):
    return {
        "name": "real_result_%s_dirty" % tool,
        "target": "//%s:%s" % (package, target),
        "config": config,
        "tool": tool,
        "capability": "lint",
        "class": cls,
        "contains": contains,
        "absent": [],
        "linux_arm64": True,
        "macos_arm64": True,
        "windows_x86_64": windows_x86_64,
    }

IAC_CASES = [
    _iac_dirty_case("ansible_lint", "ansible", "ansible/tests", "dirty", ["command-instead-of-shell"], "shared", windows_x86_64 = False),
    dict(_iac_dirty_case("ansible_lint", "ansible", "ansible/tests", "strict", ["strict/site.yml", "no-prompting", "complexity"], "shared", windows_x86_64 = False), name = "real_result_ansible_lint_strict"),
    dict(_iac_dirty_case("ansible_lint", "ansible", "ansible/tests", "become_method", ["become_method/site.yml", "schema[playbook]"], "shared", windows_x86_64 = False), name = "real_result_ansible_lint_become_method"),
    dict(_iac_dirty_case("hadolint", "dockerfile", "dockerfile/tests", "ignored", ["ignored.Dockerfile", "DL4006"]), name = "real_result_hadolint_ignored"),
    _iac_dirty_case("bicep", "bicep", "bicep/tests", "dirty", ["no-unused-params", "BCP033"], "shared"),
    dict(_iac_dirty_case("bicep", "bicep", "bicep/tests", "strict_dirty", ["strict_dirty.bicep", "use-description-params", "use-description-vars", "use-description-outputs"], "shared"), name = "real_result_bicep_strict_dirty"),
    _iac_dirty_case("cfn_lint", "cloudformation", "cloudformation/tests", "dirty", ["E3002"]),
    _iac_dirty_case("hadolint", "dockerfile", "dockerfile/tests", "dirty", ["DL4006"]),
    _iac_dirty_case("helm", "helm", "helm/tests/fixtures/dirty", "dirty", ["got number, want string"]),
    _iac_dirty_case("kubeconform", "kubernetes", "kubernetes/tests", "dirty", ["got number, want string"]),
    split_case("helm", "lint", "helm", "without_schemas_clean", "//helm/tests/fixtures/dirty:dirty_without_schemas", "helm/tests/fixtures/dirty/Chart.yaml", "got number, want string", config = "default"),
    split_case("helm", "lint", "helm", "subchart", "//helm/tests/fixtures/subchart:dirty", "helm/tests/fixtures/subchart/Chart.yaml", "rendered charts/dep/templates/configmap.yaml", config = "default"),
    split_case("trivy_config", "lint", "helm", "subchart", "//helm/tests/fixtures/subchart:dirty", "helm/tests/fixtures/subchart/Chart.yaml", "KSV-0109", config = "default"),
    split_case("cfn_lint", "lint", "cloudformation", "clean", "//cloudformation/tests/conformance:conformance", "cloudformation/tests/conformance/clean.yaml", "E3002", config = "default"),
    split_case("kubeconform", "lint", "kubernetes", "clean", "//kubernetes/tests/conformance:conformance", "kubernetes/tests/conformance/clean.yaml", "got number, want string", config = "default"),
    split_case("ansible_lint", "lint", "ansible", "clean", "//ansible/tests/conformance:conformance", "ansible/tests/conformance/clean.yml", "command-instead-of-shell"),
    split_case("container_structure_test", "typecheck", "oci_image", "clean", "//core/quality/testdata/oci_image:clean", "core/quality/testdata/oci_image/BUILD.bazel", "does not match config user"),
    split_case("container_structure_test", "typecheck", "oci_image", "dirty", "//core/quality/testdata/oci_image:dirty", "core/quality/testdata/oci_image/BUILD.bazel", "does not match config user"),
    split_case("trivy_image_config", "lint", "oci_image", "clean", "//core/quality/testdata/oci_image:clean", "core/quality/testdata/oci_image/BUILD.bazel", "root"),
    split_case("trivy_image_config", "lint", "oci_image", "dirty", "//core/quality/testdata/oci_image:dirty", "core/quality/testdata/oci_image/BUILD.bazel", "root"),
    split_case("opa", "typecheck", "rego", "clean", "//rego/tests/conformance:conformance", "rego/tests/conformance/clean.rego", "unsafe"),
    split_case("opa", "typecheck", "rego", "dirty", "//rego/tests/conformance:type_dirty", "rego/tests/conformance/type_dirty.rego", "unsafe"),
    split_case("opa", "typecheck", "rego", "strict_dirty", "//rego/tests/conformance:strict_dirty", "rego/tests/conformance/strict_dirty.rego", "unused"),
    split_case("regal", "lint", "rego", "clean", "//rego/tests/conformance:conformance", "rego/tests/conformance/clean.rego", "prefer-snake-case"),
    split_case("regal", "lint", "rego", "dirty", "//rego/tests/conformance:lint_dirty", "rego/tests/conformance/lint_dirty.rego", "prefer-snake-case"),
    split_case("tflint", "lint", "terraform", "clean", "//terraform/tests/conformance:conformance", "terraform/tests/conformance/clean/main.tf", "terraform_unused_declarations"),
    split_case("tflint", "lint", "terraform", "module_version_dirty", "//terraform/tests/conformance:module_version_dirty", "terraform/tests/conformance/module_version_dirty/main.tf", "terraform_module_version"),
    split_case("tflint", "lint", "terraform", "dirty", "//terraform/tests/conformance:lint_dirty", "terraform/tests/conformance/lint_dirty/main.tf", "terraform_unused_declarations"),
    split_case("trivy_config", "lint", "terraform", "clean", "//terraform/tests/conformance:conformance", "terraform/tests/conformance/clean/main.tf", "AWS-0017", config = "opt_in"),
    split_case("trivy_config", "lint", "terraform", "dirty", "//terraform/tests/conformance:trivy_dirty", "terraform/tests/conformance/trivy_dirty/main.tf", "AWS-0017", config = "opt_in"),
    split_case("trivy_config", "lint", "terraform", "unknown_interface_dirty", "//terraform/tests/conformance:trivy_unknown_interface_dirty", "terraform/tests/conformance/trivy_unknown_interface_dirty/main.tf", "AZU-0068", config = "opt_in"),
    split_case("trivy_config", "lint", "terraform", "module_dirty", "//terraform/tests/conformance:trivy_module_dirty", "terraform/tests/conformance/trivy_module_dirty/main.tf", "AWS-0096", config = "opt_in"),
    split_case("trivy_config", "lint", "bicep", "bicep_clean", "//bicep/tests/conformance:conformance", "bicep/tests/conformance/clean.bicep", "AZU-"),
    split_case("trivy_config", "lint", "bicep", "bicep_dirty", "//bicep/tests/conformance:trivy_dirty", "bicep/tests/conformance/trivy_dirty.bicep", "AZU-"),
    split_case("trivy_config", "lint", "bicep", "bicep_no_properties_dirty", "//bicep/tests/conformance:trivy_no_properties_dirty", "bicep/tests/conformance/trivy_no_properties_dirty.bicep", "AZU-0011"),
    split_case("trivy_config", "lint", "bicep", "bicep_module_dirty", "//bicep/tests/conformance:trivy_module_dirty", "bicep/tests/conformance/trivy_module_dirty.bicep", "AZU-0008"),
    split_case("trivy_config", "lint", "bicep", "bicep_registry_dirty", "//bicep/tests:registry_dirty", "bicep/tests/fixtures/module/registry_storage.bicep", "AZU-"),
    split_case("bicep", "lint", "bicep", "registry_dirty", "//bicep/tests:registry_dirty", "bicep/tests/fixtures/module/registry_mismatch.bicep", "BCP036"),
    split_case("terraform", "format", "terraform", "format_clean", "//terraform/tests/conformance:conformance", "terraform/tests/conformance/clean/main.tf", "terraform/tests/conformance/format_dirty/main.tf"),
    split_case("terraform", "format", "terraform", "unformatted", "//terraform/tests/conformance:format_dirty", "terraform/tests/conformance/format_dirty/main.tf", "terraform/tests/conformance/format_dirty/main.tf"),
    split_case("terraform", "typecheck", "terraform", "typecheck_clean", "//terraform/tests/conformance:conformance", "terraform/tests/conformance/clean/main.tf", "validate"),
]
