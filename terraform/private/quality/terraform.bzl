"""Terraform real quality aspects."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:pipeline.bzl", "real_request_tool_env")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//terraform/private:providers.bzl", "TerraformModuleInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "terraform": {
        "engine": "split",
        "env": [["CHECKPOINT_DISABLE", "1"], ["TF_IN_AUTOMATION", "1"], ["TF_INPUT", "0"]],
        "kind": "file",
        "resources": "light",
        "shard": "terraform",
        "split_typecheck": True,
    },
    "tflint": {
        "config": real_config_flag("//config:config_tflint"),
        "engine": "split",
        "env": [["CHECKPOINT_DISABLE", "1"]],
        "kind": "file",
        "resources": "tiny",
        "shard": "terraform",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["terraform"],
        "config": real_config_flag("//config:config_trivy_config"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "terraform",
    },
}

_PREFLIGHT_ATTRS = {
    "_dx": attr.label(default = "@dx_prebuilt//dx:terraform_preflight", executable = True, cfg = "exec", doc = "The dx whose terraform_preflight subcommand rejects unsafe module sources before terraform or trivy reads them."),
}

SHARD_SPECS = {
    "real_terraform_format": {
        "capability": "format",
        "doc": "Additive Terraform format family aspect (terraform fmt).",
        "shard": "terraform",
    },
    "real_terraform_lint": {
        "capability": "lint",
        "doc": "Additive Terraform lint family aspect (tflint, trivy).",
        "extra_attrs": _PREFLIGHT_ATTRS,
        "shard": "terraform",
    },
    "real_terraform_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Terraform typecheck family aspect (terraform init and validate, offline).",
        "extra_attrs": _PREFLIGHT_ATTRS,
        "shard": "terraform",
    },
}

def _preflight_context(ctx):
    """Returns the inputs and options that put `dx terraform_preflight` on the tool's path tools."""
    return {
        "inputs": [ctx.executable._dx],
        "options": {"path_tools": [("terraform_preflight", ctx.executable._dx, ["terraform_preflight"])]},
    }

def _trivy_hook(_target, ctx, _resolved, capability, _what, _shared):
    if capability != "lint":
        return real_context()
    return real_context(**_preflight_context(ctx))

def _terraform_hook(target, ctx, resolved, capability, what, shared):
    if capability != "typecheck":
        return real_context()

    lists = default_files_hook(["tf", "json", "hcl"])(target, ctx, resolved, capability, what, shared).resolve_lists
    providers = target[TerraformModuleInfo].providers.values() if TerraformModuleInfo in target else []
    mirror_roots = {provider.mirror_root: True for provider in providers}
    env = [real_request_tool_env("DX_TERRAFORM_PLUGIN_DIRS", "|".join(sorted(mirror_roots.keys())))]
    return real_context(
        transitive_inputs = [provider.files for provider in providers],
        resolve_lists = lists,
        env = env,
        **_preflight_context(ctx)
    )

HOOK_ORDER = ["terraform", "trivy_config"]

HOOKS = {
    "terraform": _terraform_hook,
    "trivy_config": _trivy_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_terraform_format_aspect = real_make_aspect(_CFG, "real_terraform_format")

real_terraform_lint_aspect = real_make_aspect(_CFG, "real_terraform_lint")

real_terraform_typecheck_aspect = real_make_aspect(_CFG, "real_terraform_typecheck")
