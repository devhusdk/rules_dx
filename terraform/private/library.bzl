"""The terraform_library rule."""

load("//core:wrapper.bzl", "dx_quality_sources")
load("//terraform/private/quality:checks.bzl", "TERRAFORM_SOURCE_SPECS")
load(":providers.bzl", "TerraformModuleInfo", "TerraformProviderInfo")

visibility("private")

def _merge(label, merged, provider):
    kept = merged.get(provider.source)
    if kept == None:
        merged[provider.source] = provider
    elif kept.version != provider.version:
        fail("terraform_library %s: provider %s is required at versions %s and %s" % (label, provider.source, kept.version, provider.version))

def collect_providers(label, own, deps):
    """Merges providers by source and fails when one source appears at two versions."""
    merged = {}
    for provider in own:
        _merge(label, merged, provider)
    for dep in deps:
        for provider in dep.providers.values():
            _merge(label, merged, provider)
    return TerraformModuleInfo(providers = merged)

def _terraform_library_impl(ctx):
    info = collect_providers(
        str(ctx.label),
        [p[TerraformProviderInfo] for p in ctx.attr.providers],
        [d[TerraformModuleInfo] for d in ctx.attr.deps],
    )
    return [
        DefaultInfo(files = depset(
            ctx.files.srcs,
            transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
        )),
        dx_quality_sources(ctx.files.srcs, TERRAFORM_SOURCE_SPECS, str(ctx.label)),
        info,
    ]

terraform_library = rule(
    implementation = _terraform_library_impl,
    doc = "Owns the Terraform files of one module for dx format and lint.",
    attrs = {
        "deps": attr.label_list(providers = [TerraformModuleInfo], doc = "Terraform modules this module calls."),
        "providers": attr.label_list(
            cfg = "exec",
            providers = [TerraformProviderInfo],
            doc = "Providers of the module, from the terraform extension hub.",
        ),
        "srcs": attr.label_list(allow_files = [".tf", ".tfvars", ".tftest.hcl", ".tfmock.hcl"], doc = "Terraform files of this module."),
    },
)
