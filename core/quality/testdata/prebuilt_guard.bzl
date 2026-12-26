"""The check and docs aspects of the prebuilt guard's languages; refresh with `bazel run //core/quality/testdata:update_prebuilt_guard`."""

load("//ansible/private/quality:ansible.bzl", _real_ansible_format_aspect = "real_ansible_format_aspect", _real_ansible_lint_aspect = "real_ansible_lint_aspect")
load("//avro/private/quality:avro.bzl", _real_avro_lint_aspect = "real_avro_lint_aspect", _real_avro_typecheck_aspect = "real_avro_typecheck_aspect")
load("//capnproto/private/quality:capnproto.bzl", _real_capnp_lint_aspect = "real_capnp_lint_aspect", _real_capnp_typecheck_aspect = "real_capnp_typecheck_aspect")
load("//cc/private/quality:cc.bzl", _real_cc_format_aspect = "real_cc_format_aspect", _real_cc_lint_aspect = "real_cc_lint_aspect", _real_cc_typecheck_aspect = "real_cc_typecheck_aspect")
load("//cloudformation/private/quality:cloudformation.bzl", _real_cloudformation_lint_aspect = "real_cloudformation_lint_aspect")
load("//core/quality:families/core.bzl", _real_format_aspect = "real_format_aspect", _real_lint_aspect = "real_lint_aspect", _real_typecheck_aspect = "real_typecheck_aspect")
load("//core/quality:families/go_module.bzl", _real_go_module_format_aspect = "real_go_module_format_aspect")
load("//core/quality:families/protobuf.bzl", _real_protobuf_format_aspect = "real_protobuf_format_aspect", _real_protobuf_lint_aspect = "real_protobuf_lint_aspect", _real_protobuf_typecheck_aspect = "real_protobuf_typecheck_aspect")
load("//core/quality:families/text.bzl", _real_text_lint_aspect = "real_text_lint_aspect")
load("//core/quality:families/yaml.bzl", _real_yaml_format_aspect = "real_yaml_format_aspect", _real_yaml_lint_aspect = "real_yaml_lint_aspect")
load("//flatbuffers/private/quality:flatbuffers.bzl", _real_flatbuffers_lint_aspect = "real_flatbuffers_lint_aspect", _real_flatbuffers_typecheck_aspect = "real_flatbuffers_typecheck_aspect")
load("//go/private/quality:go.bzl", _real_go_format_aspect = "real_go_format_aspect", _real_go_lint_aspect = "real_go_lint_aspect", _real_go_typecheck_aspect = "real_go_typecheck_aspect")
load("//java/private/quality:jvm.bzl", _real_jvm_format_aspect = "real_jvm_format_aspect", _real_jvm_lint_aspect = "real_jvm_lint_aspect", _real_jvm_typecheck_aspect = "real_jvm_typecheck_aspect", _real_spotbugs_lint_aspect = "real_spotbugs_lint_aspect")
load("//lua/private/quality:lua.bzl", _real_lua_format_aspect = "real_lua_format_aspect", _real_lua_lint_aspect = "real_lua_lint_aspect", _real_lua_typecheck_aspect = "real_lua_typecheck_aspect")
load("//python/private/quality:python.bzl", _real_python_format_aspect = "real_python_format_aspect", _real_python_lint_aspect = "real_python_lint_aspect", _real_python_typecheck_aspect = "real_python_typecheck_aspect")
load("//rust/private/quality:rust.bzl", _real_rust_format_aspect = "real_rust_format_aspect", _real_rust_lint_aspect = "real_rust_lint_aspect", _real_rust_typecheck_aspect = "real_rust_typecheck_aspect")
load("//thrift/private/quality:thrift.bzl", _real_thrift_lint_aspect = "real_thrift_lint_aspect", _real_thrift_typecheck_aspect = "real_thrift_typecheck_aspect")
load("//tools/docs:aspect.bzl", _real_docs_aspect = "real_docs_aspect")
load("//tools/docs/avro:aspect.bzl", _real_avro_docs_aspect = "real_avro_docs_aspect")
load("//tools/docs/cc:aspect.bzl", _real_cc_docs_aspect = "real_cc_docs_aspect")
load("//tools/docs/go:aspect.bzl", _real_go_docs_aspect = "real_go_docs_aspect")
load("//tools/docs/jvm:aspect.bzl", _real_jvm_docs_aspect = "real_jvm_docs_aspect")
load("//tools/docs/lua:aspect.bzl", _real_lua_docs_aspect = "real_lua_docs_aspect")
load("//tools/docs/protobuf:aspect.bzl", _real_protobuf_docs_aspect = "real_protobuf_docs_aspect")
load("//tools/docs/python:aspect.bzl", _real_python_docs_aspect = "real_python_docs_aspect")
load("//tools/docs/rust:aspect.bzl", _real_rust_docs_aspect = "real_rust_docs_aspect")

visibility("public")

def _root_impl(_ctx):
    return []

check_root = rule(
    implementation = _root_impl,
    doc = "Runs the check aspects of the guard's languages on `deps`.",
    attrs = {"deps": attr.label_list(doc = "Targets the aspects visit.", aspects = [_real_format_aspect, _real_go_module_format_aspect, _real_yaml_format_aspect, _real_ansible_format_aspect, _real_cc_format_aspect, _real_protobuf_format_aspect, _real_go_format_aspect, _real_jvm_format_aspect, _real_lua_format_aspect, _real_python_format_aspect, _real_rust_format_aspect, _real_lint_aspect, _real_text_lint_aspect, _real_yaml_lint_aspect, _real_ansible_lint_aspect, _real_avro_lint_aspect, _real_capnp_lint_aspect, _real_cc_lint_aspect, _real_cloudformation_lint_aspect, _real_protobuf_lint_aspect, _real_flatbuffers_lint_aspect, _real_go_lint_aspect, _real_jvm_lint_aspect, _real_spotbugs_lint_aspect, _real_lua_lint_aspect, _real_python_lint_aspect, _real_rust_lint_aspect, _real_thrift_lint_aspect, _real_typecheck_aspect, _real_avro_typecheck_aspect, _real_capnp_typecheck_aspect, _real_cc_typecheck_aspect, _real_protobuf_typecheck_aspect, _real_flatbuffers_typecheck_aspect, _real_go_typecheck_aspect, _real_jvm_typecheck_aspect, _real_lua_typecheck_aspect, _real_python_typecheck_aspect, _real_rust_typecheck_aspect, _real_thrift_typecheck_aspect])},
)

docs_root = rule(
    implementation = _root_impl,
    doc = "Runs the docs aspects of the guard's languages on `deps`.",
    attrs = {"deps": attr.label_list(doc = "Targets the aspects visit.", aspects = [_real_docs_aspect, _real_avro_docs_aspect, _real_cc_docs_aspect, _real_go_docs_aspect, _real_jvm_docs_aspect, _real_lua_docs_aspect, _real_protobuf_docs_aspect, _real_python_docs_aspect, _real_rust_docs_aspect])},
)
