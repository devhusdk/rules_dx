"""The rebuilt_identical_test for TypeScript, which sees the modules generated for Protocol Buffers."""

load("//typescript/private:proto.bzl", "ts_proto_aspect")
load(":action_replay.bzl", "full_replay_aspect_requiring")
load(":rebuilt_identical.bzl", "rebuilt_identical_rule")

visibility("//typescript/tests/...")

_typescript_replay_aspect = full_replay_aspect_requiring([ts_proto_aspect])

typescript_rebuilt_identical_test = rebuilt_identical_rule(_typescript_replay_aspect)
