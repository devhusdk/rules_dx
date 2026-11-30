"""Analysis test that go_tool_binary builds the rules_go builder with GOMAXPROCS=4."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

def _gomaxprocs(actions):
    for action in actions:
        if action.mnemonic == "GoToolchainBinaryBuild" and "GOMAXPROCS" in action.env:
            return action.env["GOMAXPROCS"]
    for action in actions:
        for line in (action.content if action.mnemonic == "FileWrite" else "").splitlines():
            if line.startswith("set GOMAXPROCS="):
                return line.removeprefix("set GOMAXPROCS=")
    return None

def _impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, "4", _gomaxprocs(analysistest.target_actions(env)))
    return analysistest.end(env)

tool_binary_gomaxprocs_test = analysistest.make(_impl)
