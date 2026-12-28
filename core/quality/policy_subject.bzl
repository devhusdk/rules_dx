"""Analysis subject exposing an aggregate workspace policy."""

load("//config:config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality/private:native_config_impl.bzl", "policy_config_targets")
load("//core/testing:providers.bzl", "DxSubjectInfo")
load(":policy.bzl", "QualityPolicyInfo")
load(":sources.bzl", "CAPABILITIES")

visibility(["//config/...", "//core/..."])

_SHIPPED_PREFIX = "core/quality/configs/"

def _shipped_configs_impl(_settings, _attr):
    return {"//config:" + name: str(Label(label)) for name, label in CONFIG_FLAG_DEFAULTS.items()}

_shipped_configs = transition(
    implementation = _shipped_configs_impl,
    inputs = [],
    outputs = ["//config:" + name for name in CONFIG_FLAG_DEFAULTS],
)

def _policy_subject_impl(ctx):
    fields = {}
    family_ids = ctx.attr.family_ids or ctx.attr.policy[QualityPolicyInfo].families.keys()
    for family_id in sorted(family_ids):
        section = ctx.attr.policy[QualityPolicyInfo].families[family_id]
        for capability in CAPABILITIES:
            fields["family." + family_id + "." + capability] = ",".join(
                getattr(section, capability),
            )
            fields["disabled." + family_id + "." + capability] = str(
                capability in section.disabled,
            )
    configs = {} if ctx.attr.family_ids else policy_config_targets(ctx.attr.policy[QualityPolicyInfo], ctx.attr._config_flags)
    for tool_id in sorted(configs.keys()):
        path = configs[tool_id][DxNativeConfigInfo].config.short_path
        package = configs[tool_id].label.package
        if ctx.attr.fold_shipped_configs and package.startswith(_SHIPPED_PREFIX):
            path = "shipped:" + package[len(_SHIPPED_PREFIX):].split("/")[0]
        fields["config." + tool_id] = path
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = fields),
    ]

policy_subject = rule(
    implementation = _policy_subject_impl,
    cfg = _shipped_configs,
    doc = "Analysis subject reporting a workspace quality policy.",
    attrs = {
        "family_ids": attr.string_list(
            doc = "Families to report; when set, configs are not reported. Empty reports every family.",
        ),
        "fold_shipped_configs": attr.bool(
            doc = "Report a config shipped under core/quality/configs as shipped:<tool dir> instead of its file path.",
        ),
        "policy": attr.label(
            doc = "Quality policy target whose families are reported as subject fields.",
            providers = [QualityPolicyInfo],
        ),
        "_config_flags": attr.label_list(default = ["//config:" + name for name in CONFIG_FLAG_DEFAULTS]),
    },
)
