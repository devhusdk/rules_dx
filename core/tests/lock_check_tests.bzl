"""Analysis tests for the dx_lock_check validation action."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:lock_check.bzl", "dx_lock_check")
load("//core/private/testing:defs.bzl", "target_test")

_DIR = "fixtures/lock_check/"

def _check_action(env, target):
    actions = [a for a in analysistest.target_actions(env) if a.mnemonic == "DxLockCheck"]
    asserts.equals(env, 1, len(actions))
    validation = target[OutputGroupInfo]._validation.to_list()
    asserts.equals(env, actions[0].outputs.to_list(), validation)
    return actions[0]

def _basenames(files):
    return sorted([f.basename for f in files if "/fixtures/lock_check/" in f.short_path])

def _argv_tail(action):
    return [arg for arg in action.argv if arg.startswith("--set=") or arg.startswith("--ecosystem=")]

def _fresh_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["nuget.lock.json", "paket.dependencies", "paket.lock"], _basenames(action.inputs.to_list()))
    asserts.equals(env, ["--set=fresh", "--ecosystem=nuget"], _argv_tail(action))
    asserts.true(env, [a for a in action.argv if a.startswith("--lock=") and a.endswith("/fresh/nuget.lock.json")] != [])

def _stale_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["nuget.lock.json", "paket.dependencies"], _basenames(action.inputs.to_list()))
    asserts.equals(env, ["--set=stale", "--ecosystem=nuget"], _argv_tail(action))

def _missing_impl(env, target):
    action = _check_action(env, target)
    asserts.equals(env, ["paket.dependencies"], _basenames(action.inputs.to_list()))
    asserts.equals(env, [], [a for a in action.argv if a.startswith("--lock=")])

_fresh_test = target_test(_fresh_impl)
_stale_test = target_test(_stale_impl)
_missing_test = target_test(_missing_impl)

def lock_check_tests(name):
    """Declares a fresh, a stale and a missing lock check and their analysis tests."""
    dx_lock_check(name = name + "_fresh", set = "fresh", ecosystem = "nuget", dir = _DIR + "fresh")
    for case in ["stale", "missing"]:
        dx_lock_check(name = name + "_" + case, set = case, ecosystem = "nuget", dir = _DIR + case, tags = ["manual"])
    _fresh_test(name = name + "_fresh_test", target_under_test = ":" + name + "_fresh")
    _stale_test(name = name + "_stale_test", target_under_test = ":" + name + "_stale")
    _missing_test(name = name + "_missing_test", target_under_test = ":" + name + "_missing")
    native.test_suite(name = name, tests = [":" + name + "_" + case + "_test" for case in ["fresh", "stale", "missing"]])
