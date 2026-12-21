"""Exposes the resolved CARGO_PKG_LICENSE of rules_rs crates."""

visibility("private")

CRATE_ENV = "cargo_toml_env_vars.env"

def _crate_license_aspect_impl(target, ctx):
    """Exposes the cargo env file of one external crate target."""
    envs = [
        f
        for f in getattr(ctx.rule.files, "rustc_env_files", [])
        if f.basename == CRATE_ENV and f.owner.package == "" and target.label.repo_name != ""
    ]
    return [OutputGroupInfo(dx_crate_licenses = depset(envs))]

crate_license_aspect = aspect(
    implementation = _crate_license_aspect_impl,
    doc = "Exposes the cargo env file of an external crate in dx_crate_licenses.",
)
