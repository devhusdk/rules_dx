"""Analysis test that go_tool_binary builds the rules_go builder with GOMAXPROCS=4."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "actions_test")

visibility("private")

def _gomaxprocs(actions):
    for action in actions:
        if action.mnemonic == "GoToolchainBinaryBuild" and "GOMAXPROCS" in action.env:
            return action.env["GOMAXPROCS"]
    for action in actions:
        for line in (action.content if action.mnemonic == "FileWrite" else "").splitlines():
            if line.startswith("set GOMAXPROCS="):
                return line.removeprefix("set GOMAXPROCS=")
    return None

def _impl(env, actions):
    asserts.equals(env, "4", _gomaxprocs(actions))

tool_binary_gomaxprocs_test = actions_test(_impl)
