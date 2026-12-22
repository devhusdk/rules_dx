"""Builds targets that generate CommonJS from protos."""

load("//core/testing:configured_srcs.bzl", "configured_srcs_rule")

visibility("private")

commonjs_srcs = configured_srcs_rule({
    str(Label("//config:typescript_proto_import_style")): "legacy_commonjs",
})
