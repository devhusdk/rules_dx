"""Creates @dx_rust_settings, whose defs.bzl says if the runtime reset names the rules_rust settings."""

def rust_settings_bzl(value):
    """Returns defs.bzl for a DX_RUST_SETTINGS value, or None when the value is not unset or off."""
    if value not in (None, "", "off"):
        return None
    return '"""Whether the runtime reset names the rules_rust settings."""\n\nRUST_SETTINGS = {}\n'.format(value != "off")

def _dx_rust_settings_impl(rctx):
    value = rctx.getenv("DX_RUST_SETTINGS")
    bzl = rust_settings_bzl(value)
    if bzl == None:
        fail("dx_rust_settings: --repo_env=DX_RUST_SETTINGS takes only off, not " + value)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["defs.bzl"], visibility = ["//visibility:public"])\n')
    rctx.file("defs.bzl", bzl)
    return rctx.repo_metadata(reproducible = True)

dx_rust_settings = repository_rule(
    implementation = _dx_rust_settings_impl,
    environ = ["DX_RUST_SETTINGS"],
    doc = "Sets RUST_SETTINGS in defs.bzl to False under --repo_env=DX_RUST_SETTINGS=off, else True.",
)
