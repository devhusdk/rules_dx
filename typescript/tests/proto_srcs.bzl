"""Test access to the TypeScript proto sources rule."""

load("//typescript/private:proto.bzl", _ts_proto_srcs = "ts_proto_srcs")

visibility(["//gazelle/protobuf/tests/..."])

ts_proto_srcs = _ts_proto_srcs
