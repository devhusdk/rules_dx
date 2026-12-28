"""The checks on the composer hub BUILD file."""

load("//core:pins.bzl", "lock_problems")
load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//php/private/lock:hub.bzl", "build_file", "dependency_cycles", "shared_build_file")
load("//php/private/lock:repo.bzl", "composer_problems")

visibility("private")

_WITH_DEPS = build_file({
    "deps": ["psr/http-message", "symfony/deprecation-contracts"],
    "extra": {"composer_manifest": {"name": "psr/http-factory", "type": "library"}},
    "name": "psr/http-factory",
    "version": "1.1.0",
})

_NO_DEPS = build_file({
    "extra": {"composer_manifest": {"name": "psr/http-message"}},
    "name": "psr/http-message",
    "version": "2.0",
})

_ARCHIVE = {
    "sha256": "a3c397252b6c1c15e60ad6fae927d61edbf4059f3473080bb1b3b40deabf80d2",
    "strip_prefix": "php-fig-http-factory-2b4765f",
    "type": "zip",
    "urls": ["https://api.github.com/repos/php-fig/http-factory/zipball/2b4765fddfe3b508ac62f829e852b1501d3f6e8a"],
}

_SHARED = shared_build_file([{"name": "psr/http-factory"}, {"name": "psr/http-message"}])

def _package(name, deps = [], **overrides):
    package = {
        "archives": [_ARCHIVE],
        "deps": deps,
        "extra": {"composer_manifest": {"name": name}},
        "name": name,
        "version": "1.0.0",
    }
    package.update(overrides)
    return package

def _lock(*packages, **overrides):
    lock = {"ecosystem": "composer", "packages": list(packages), "schema": 1}
    lock.update(overrides)
    return lock

_FACTORY = _package("psr/http-factory", deps = ["psr/http-message"])
_MESSAGE = _package("psr/http-message")

def _problems(*packages, **overrides):
    lock = _lock(*packages, **overrides)
    return lock_problems(lock) or composer_problems(lock)

def _lock_checks():
    return [
        expect_equal("a pinned lock with resolved edges has no problem", _problems(_FACTORY, _MESSAGE), []),
        expect_equal("a package without a composer manifest fails", _problems(_package("psr/http-message", extra = {})), ["package psr/http-message has no composer_manifest object"]),
        expect_equal("another ecosystem fails", _problems(_MESSAGE, ecosystem = "npm"), ["has ecosystem \"npm\", not composer"]),
    ]

def _target(text, name):
    return build_targets(text)[name]

_CIRCLE = [
    _package("acme/app", deps = ["acme/disk"]),
    _package("acme/disk", deps = ["acme/local", "psr/http-message"]),
    _package("acme/local", deps = ["acme/disk", "psr/http-factory"]),
    _FACTORY,
    _MESSAGE,
]

def _cycle_checks():
    cycles = dependency_cycles(_CIRCLE)
    disk = build_targets(build_file(_CIRCLE[1], cycles["acme/disk"]))
    return [
        expect_equal("packages that need each other are one circle, without what they need or what needs them", cycles, {
            "acme/disk": ["acme/disk", "acme/local"],
            "acme/local": ["acme/disk", "acme/local"],
        }),
        expect_equal("a package that requires itself is a circle of one", dependency_cycles([_package("acme/self", deps = ["acme/self"])]), {"acme/self": ["acme/self"]}),
        expect_equal("two circles stay apart when one needs the other", dependency_cycles([
            _package("a/a", deps = ["a/b"]),
            _package("a/b", deps = ["a/a", "b/a"]),
            _package("b/a", deps = ["b/b"]),
            _package("b/b", deps = ["b/a"]),
        ]), {"a/a": ["a/a", "a/b"], "a/b": ["a/a", "a/b"], "b/a": ["b/a", "b/b"], "b/b": ["b/a", "b/b"]}),
        expect_equal("the target of a package in a circle brings the whole circle", [disk["disk"].kind, disk["disk"].kwargs["deps"]], ["php_composer_cycle", ["//acme/disk:disk.own", "//acme/local:local.own"]]),
        expect_equal("the package itself keeps only the deps outside the circle", [disk["disk.own"].kind, disk["disk.own"].kwargs["deps"]], ["php_composer_package", ["//psr/http-message"]]),
    ]

def _checks():
    return [
        expect_equal("a package target is the last name segment", _target(_WITH_DEPS, "http-factory").kind, "php_composer_package"),
        expect_equal("a file named like the target is not its label", [_target(_WITH_DEPS, "http-factory").kwargs[key] for key in ["srcs", "files_root"]], [["//psr/http-factory/files:__dx_files__"], "files"]),
        expect_equal("the package name is the composer name", [_target(_WITH_DEPS, "http-factory").kwargs[key] for key in ["package", "version"]], ["psr/http-factory", "1.1.0"]),
        expect_equal("the manifest is carried as JSON", json.decode(_target(_WITH_DEPS, "http-factory").kwargs["manifest_json"]), {"name": "psr/http-factory", "type": "library"}),
        expect_equal("a dependency is a label of the hub", _target(_WITH_DEPS, "http-factory").kwargs["deps"], ["//psr/http-message", "//symfony/deprecation-contracts"]),
        expect_equal("a package without dependencies has an empty list", _target(_NO_DEPS, "http-message").kwargs["deps"], []),
        expect_equal("the packages share one folder and its autoloader", [_target(_WITH_DEPS, "http-factory").kwargs[key] for key in ["tree", "autoload"]], ["//_dx:psr/http-factory", "//_dx:autoload"]),
        expect_equal("the shared folder has one copy of every package", [target.kwargs["package"] for target in build_targets(_SHARED).values() if target.kind == "php_package_tree"], ["psr/http-factory", "psr/http-message"]),
        expect_equal("a shared copy reads the files of its package", [_target(_SHARED, "psr/http-factory").kwargs[key] for key in ["srcs", "files_root"]], [["//psr/http-factory/files:__dx_files__"], "psr/http-factory/files"]),
        expect_equal("the load is the php rules", parse_build(_NO_DEPS).calls[0].args, [str(Label("//php/private:php.bzl")), "php_composer_package"]),
    ]

php_hub_tests = load_tests(_checks, _lock_checks, _cycle_checks)
