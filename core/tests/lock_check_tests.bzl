"""Analysis tests for the dx_lock_check validation action."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:lock_check.bzl", "dx_lock_check")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_DIR = "fixtures/lock_check/"

def _check_action(env, target):
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxLockCheck"]
    asserts.equals(env, 1, len(actions))
    validation = target[OutputGroupInfo]._validation.to_list()
    asserts.equals(env, actions[0].outputs.to_list(), validation)
    return actions[0]

def _basenames(files):
    return sorted([f.basename for f in files if "/fixtures/lock_check/" in f.short_path])

def _options(action):
    pairs = [arg[2:].split("=", 1) for arg in action.argv if arg.startswith("--") and "=" in arg]
    return {key: value for key, value in pairs}

def _fresh_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["nuget.lock.json", "paket.dependencies", "paket.lock"], _basenames(action.inputs.to_list()))
    options = _options(action)
    asserts.equals(env, "fresh", options.get("set"), "--set")
    asserts.equals(env, "nuget", options.get("ecosystem"), "--ecosystem")
    asserts.true(env, options.get("lock", "").endswith("/fresh/nuget.lock.json"), "--lock=%s" % options.get("lock"))

def _stale_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["nuget.lock.json", "paket.dependencies"], _basenames(action.inputs.to_list()))
    options = _options(action)
    asserts.equals(env, "stale", options.get("set"), "--set")
    asserts.equals(env, "nuget", options.get("ecosystem"), "--ecosystem")

def _missing_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["paket.dependencies"], _basenames(action.inputs.to_list()))
    asserts.false(env, "lock" in _options(action), "a missing lock passes no --lock")

_fresh_test = target_test(_fresh_impl)
_stale_test = target_test(_stale_impl)
_missing_test = target_test(_missing_impl)

def lock_check_tests(name):
    """Declares a fresh, a stale and a missing lock check and their analysis tests."""
    dx_lock_check(name = name + "_fresh", set = "fresh", ecosystem = "nuget", dir = _DIR + "fresh")
    for case in ["stale", "missing"]:
        dx_lock_check(name = name + "_" + case, set = case, ecosystem = "nuget", dir = _DIR + case, tags = ["manual"])
    _fresh_test(name = name + "_fresh_test", size = "small", target_under_test = ":" + name + "_fresh")
    _stale_test(name = name + "_stale_test", size = "small", target_under_test = ":" + name + "_stale")
    _missing_test(name = name + "_missing_test", size = "small", target_under_test = ":" + name + "_missing")
    native.test_suite(name = name, tests = [":" + name + "_" + case + "_test" for case in ["fresh", "stale", "missing"]])
