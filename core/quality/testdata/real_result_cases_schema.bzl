"""Real-result cases for schema and interface definition tools."""

load(":real_result_case_kinds.bzl", "split_case")

visibility("private")

SCHEMA_CASES = [
    split_case("buf", "lint", "protobuf", "clean", "//core/quality/tests/fixtures/consumer_policy:clean_protobuf", "core/quality/tests/fixtures/consumer_policy/protobuf_module/fixtures/v1/greet.proto", "PACKAGE"),
    split_case("buf", "lint", "protobuf", "dirty", "//core/quality/testdata/buf_dirty:lint_dirty", "core/quality/testdata/buf_dirty/lint_dirty.proto", "PACKAGE"),
    split_case("buf", "lint", "protobuf", "ignore_dirty", "//core/quality/testdata/buf_dirty:ignore_dirty", "core/quality/testdata/buf_dirty/ignore_dirty.proto", "PACKAGE_VERSION_SUFFIX"),
    split_case("buf", "lint", "protobuf", "stable_import_dirty", "//core/quality/testdata/buf_dirty:stable_user", "core/quality/testdata/buf_dirty/stable_user.proto", "STABLE_PACKAGE_NO_IMPORT_UNSTABLE"),
    split_case("buf", "typecheck", "protobuf", "typecheck_clean", "//core/quality/tests/fixtures/consumer_policy:clean_protobuf", "core/quality/tests/fixtures/consumer_policy/protobuf_module/fixtures/v1/greet.proto", "Missing", config = "default"),
    split_case("buf", "typecheck", "protobuf", "typecheck_dirty", "//core/quality/testdata/buf_dirty:typecheck_dirty", "core/quality/testdata/buf_dirty/typecheck_dirty.proto", "Missing", config = "default"),
    split_case("buf", "format", "protobuf", "format_clean", "//core/quality/tests/fixtures/consumer_policy:clean_protobuf", "core/quality/tests/fixtures/consumer_policy/protobuf_module/fixtures/v1/greet.proto", "file is not formatted"),
    split_case("buf", "format", "protobuf", "format_dirty", "//core/quality/testdata/buf_dirty:format_dirty", "core/quality/testdata/buf_dirty/format_dirty.proto", "file is not formatted"),
    split_case("capnp", "lint", "capnp", "clean", "//capnproto/tests/conformance:conformance", "capnproto/tests/conformance/clean.capnp", "Missing"),
    split_case("capnp", "lint", "capnp", "dirty", "//capnproto/tests/conformance:lint_dirty", "capnproto/tests/conformance/lint_dirty.capnp", "Missing"),
    split_case("flatc", "lint", "flatbuffers", "clean", "//flatbuffers/tests/conformance:conformance", "flatbuffers/tests/conformance/clean.fbs", "expecting"),
    split_case("flatc", "lint", "flatbuffers", "dirty", "//flatbuffers/tests/conformance:lint_dirty", "flatbuffers/tests/conformance/lint_dirty.fbs", "expecting"),
    split_case("thrift", "lint", "thrift", "clean", "//thrift/tests/conformance:conformance", "thrift/tests/conformance/clean.thrift", "syntax error"),
    split_case("thrift", "lint", "thrift", "dirty", "//thrift/tests/conformance:lint_dirty", "thrift/tests/conformance/lint_dirty.thrift", "syntax error"),
    split_case("avro_tools", "lint", "avro", "clean", "//avro/tests/conformance:conformance", "avro/tests/conformance/greet.avsc", "Missing"),
    split_case("avro_tools", "lint", "avro", "dirty", "//avro/tests/conformance:lint_dirty", "avro/tests/conformance/lint_dirty.avsc", "Missing"),
    split_case("capnp", "typecheck", "capnp", "typecheck_clean", "//capnproto/tests/conformance:conformance", "capnproto/tests/conformance/clean.capnp", "Missing", config = "default"),
    split_case("capnp", "typecheck", "capnp", "typecheck_dirty", "//capnproto/tests/conformance:lint_dirty", "capnproto/tests/conformance/lint_dirty.capnp", "Missing", config = "default"),
    split_case("flatc", "typecheck", "flatbuffers", "typecheck_clean", "//flatbuffers/tests/conformance:conformance", "flatbuffers/tests/conformance/clean.fbs", "expecting", config = "default"),
    split_case("flatc", "typecheck", "flatbuffers", "typecheck_dirty", "//flatbuffers/tests/conformance:lint_dirty", "flatbuffers/tests/conformance/lint_dirty.fbs", "expecting", config = "default"),
    split_case("thrift", "typecheck", "thrift", "typecheck_clean", "//thrift/tests/conformance:conformance", "thrift/tests/conformance/clean.thrift", "syntax error", config = "default"),
    split_case("thrift", "typecheck", "thrift", "typecheck_dirty", "//thrift/tests/conformance:lint_dirty", "thrift/tests/conformance/lint_dirty.thrift", "syntax error", config = "default"),
    split_case("avro_tools", "typecheck", "avro", "typecheck_clean", "//avro/tests/conformance:conformance", "avro/tests/conformance/greet.avsc", "Missing", config = "default"),
    split_case("avro_tools", "typecheck", "avro", "typecheck_dirty", "//avro/tests/conformance:lint_dirty", "avro/tests/conformance/lint_dirty.avsc", "Missing", config = "default"),
    split_case("prettier", "format", "avro", "avro_clean", "//avro/tests/conformance:conformance", "avro/tests/conformance/greet.avsc", "file is not formatted", config = "default"),
    split_case("prettier", "format", "avro", "avro_dirty", "//avro/tests/conformance:format_dirty", "avro/tests/conformance/format_dirty.avsc", "file is not formatted", config = "default"),
    split_case("redocly", "lint", "api_spec", "clean", "//api_spec/tests/conformance:conformance", "api_spec/tests/conformance/spec/clean.yaml", "operation-summary"),
    split_case("redocly", "lint", "api_spec", "dirty", "//api_spec/tests/conformance:lint_dirty", "api_spec/tests/conformance/spec/lint_dirty.yaml", "operation-summary"),
]
