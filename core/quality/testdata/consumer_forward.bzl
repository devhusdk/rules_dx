"""A consumer-style C forwarder built only from the public wrapper plumbing."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:wrapper.bzl", "dx_forward_attrs", "dx_upstream")

visibility(["//core/quality/testdata/clang_syntax"])

def _consumer_cc_forward_impl(ctx):
    upstream = dx_upstream(ctx)
    return [DefaultInfo(files = upstream[DefaultInfo].files), upstream[CcInfo]]

consumer_cc_forward = rule(
    implementation = _consumer_cc_forward_impl,
    doc = "Forwards a cc_library under a rule kind rules_dx does not know.",
    attrs = dx_forward_attrs(allow_files = [".c", ".h"], upstream_providers = [CcInfo]),
)
