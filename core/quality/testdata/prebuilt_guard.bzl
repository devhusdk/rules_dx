"""The docs aspects of the prebuilt guard's languages; refresh with `bazel run //core/quality/testdata:update_prebuilt_guard`."""

load("//tools/docs:aspect.bzl", _real_docs_aspect = "real_docs_aspect")
load("//tools/docs/avro:aspect.bzl", _real_avro_docs_aspect = "real_avro_docs_aspect")
load("//tools/docs/cc:aspect.bzl", _real_cc_docs_aspect = "real_cc_docs_aspect")
load("//tools/docs/go:aspect.bzl", _real_go_docs_aspect = "real_go_docs_aspect")
load("//tools/docs/jvm:aspect.bzl", _real_jvm_docs_aspect = "real_jvm_docs_aspect")
load("//tools/docs/lua:aspect.bzl", _real_lua_docs_aspect = "real_lua_docs_aspect")
load("//tools/docs/protobuf:aspect.bzl", _real_protobuf_docs_aspect = "real_protobuf_docs_aspect")
load("//tools/docs/python:aspect.bzl", _real_python_docs_aspect = "real_python_docs_aspect")
load("//tools/docs/rust:aspect.bzl", _real_rust_docs_aspect = "real_rust_docs_aspect")
load("//tools/docs/schema:aspect.bzl", _real_api_spec_docs_aspect = "real_api_spec_docs_aspect", _real_capnproto_docs_aspect = "real_capnproto_docs_aspect", _real_flatbuffers_docs_aspect = "real_flatbuffers_docs_aspect", _real_thrift_docs_aspect = "real_thrift_docs_aspect")

visibility("public")

def _root_impl(_ctx):
    return []

docs_root = rule(
    implementation = _root_impl,
    doc = "Runs the docs aspects of the guard's languages on `deps`.",
    attrs = {"deps": attr.label_list(doc = "Targets the aspects visit.", aspects = [_real_docs_aspect, _real_avro_docs_aspect, _real_cc_docs_aspect, _real_go_docs_aspect, _real_jvm_docs_aspect, _real_lua_docs_aspect, _real_protobuf_docs_aspect, _real_python_docs_aspect, _real_rust_docs_aspect, _real_api_spec_docs_aspect, _real_capnproto_docs_aspect, _real_flatbuffers_docs_aspect, _real_thrift_docs_aspect])},
)
