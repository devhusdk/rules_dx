"""Tests the package config and the stub pubspecs that `dart analyze` reads for a library with an in-repo and a fetched dependency."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//dart/private/quality:dart.bzl", "real_dart_typecheck_aspect")

visibility("private")

_APP = "dart/tests/fixtures/dart_app/"

def _package_files_check(env, target):
    writes = {a.outputs.to_list()[0].basename: a.content for a in target.actions if a.mnemonic in ["FileWrite", "ParameterFileWrite"]}
    configs = [json.decode(content) for name, content in writes.items() if name.endswith("-dart-package-config-typecheck.json")]
    packages = {package["name"]: package["rootUri"] for config in configs for package in config["packages"]}
    asserts.equals(env, "../" + _APP + "ledger", packages.get("ledger"), "root of the checked package")
    asserts.equals(env, "../" + _APP + "model", packages.get("model"), "root of the in-repo dependency")
    asserts.true(env, packages.get("collection", "").startswith("../_external/"), "the fetched dependency is not below _external: %s" % packages)

    stubs = {}
    for name, content in writes.items():
        if "-dart-pubspec-typecheck-" in name:
            (header, _, dependencies) = content.partition("\ndependencies:\n")
            stubs[header.split("\n")[0].removeprefix("name: ")] = [line for line in dependencies.splitlines() if not line.startswith("#")]
    in_repo = sorted([name for name, root in packages.items() if not root.startswith("../_external/")])
    asserts.equals(env, in_repo, sorted(stubs), "packages with a stub pubspec")
    for name, dependencies in stubs.items():
        asserts.equals(env, ["  %s: any" % other for other in sorted(packages) if other != name], dependencies, "dependencies in the stub pubspec of " + name)

package_files_test = target_test(
    _package_files_check,
    extra_target_under_test_aspects = [real_dart_typecheck_aspect],
)
