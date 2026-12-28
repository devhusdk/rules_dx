"""Tests that the messages about a Flutter lock name a pub command that a project of rules_dx can run."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load("@rules_flutter//flutter/private:framework_source.bzl", "dependency_constraint_message", "lock_floor_message", "missing_sdk_package_message")

visibility("private")

_LOCK = "@@//app:pubspec.lock"
_INDEX = struct(
    flutter_constraints = {_LOCK: ">=3.99.0"},
    locks = [_LOCK],
    version_locks = {},
    versions = {"meta": "1.0.0"},
)

def _pub_command_test_impl(ctx):
    env = unittest.begin(ctx)
    command = "bazel run --@rules_dx//flutter:sdk=stable @rules_dx//flutter:pub -- get --directory=app"
    messages = {
        "a lock of a newer Flutter": (lock_floor_message(_INDEX, ["stable"], "3.50.2"), command),
        "a lock that does not fit the framework": (dependency_constraint_message(_INDEX, ["stable"], "flutter_test", {"meta": "^1.19.0"}), command),
        "a package that the release does not have": (missing_sdk_package_message("flutter_old", "3.50.2"), "bazel run @rules_dx//flutter:pub -- get"),
    }
    for name, (message, want) in messages.items():
        asserts.true(env, want in message, "%s: no %r in %r" % (name, want, message))
        asserts.false(env, "@rules_flutter" in message, "%s: %r names a repository the project does not see" % (name, message))
    return unittest.end(env)

pub_command_test = unittest.make(_pub_command_test_impl)
