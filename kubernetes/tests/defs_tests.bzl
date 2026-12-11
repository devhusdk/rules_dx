"""kubernetes_library and kubernetes_schemas proofs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:owns_class_test.bzl", "owns_class_test")
load("//core/private/testing:defs.bzl", "target_test")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")

owns_kubernetes_class_test = owns_class_test("kubernetes", ["app.yaml"])

def _schemas_config_impl(env, target):
    info = target[DxNativeConfigInfo]
    asserts.equals(env, "kubeconform", info.tool_id)
    asserts.equals(env, "schemas.kubeconform.json", info.config.basename)
    asserts.equals(
        env,
        [
            "schemas.kubeconform.json",
            "schemas.kubeconform/core/deployment-apps-v1.json",
            "schemas.kubeconform/crd/example.com/widget_v1.json",
        ],
        sorted([f.short_path.removeprefix("kubernetes/tests/") for f in info.closure.to_list()]),
    )

schemas_config_test = target_test(_schemas_config_impl)
