"""The provider a hub gives on a platform that the lock has no archive for."""

load(":providers.bzl", "TerraformProviderInfo")

visibility("public")

def _missing_terraform_provider_impl(ctx):
    return [TerraformProviderInfo(
        source = ctx.attr.source,
        version = ctx.attr.version,
        target = "",
        files = depset(),
        mirror_root = "",
    )]

missing_terraform_provider = rule(
    implementation = _missing_terraform_provider_impl,
    doc = "A locked Terraform provider without files, so that the modules that use it are still formatted and linted.",
    attrs = {
        "source": attr.string(mandatory = True, doc = "Provider source address HOST/NAMESPACE/TYPE."),
        "version": attr.string(mandatory = True, doc = "Locked provider version."),
    },
)
