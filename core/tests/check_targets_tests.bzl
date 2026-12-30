"""Tests of the check targets that the shared wrapper macros declare next to a target."""

load("//core:fuzz.bzl", "dx_fuzz_runner", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_declare_library", "dx_owner_tags_error", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing:stub_target.bzl", "stub_target")

visibility("private")

_KINDS = ["format", "lint", "typecheck"]

def _recorder(declared):
    """Returns a stand-in for a rule that records the attributes of each target instead of declaring it."""

    def _record(name, **kwargs):
        declared[name] = kwargs

    return _record

def _declared(macro, name = "x", checked = True, **kwargs):
    """Returns the attributes of every target that the macro declares, by target name."""
    declared = {}
    record = _recorder(declared)
    macro(record, name, {kind: record for kind in _KINDS} if checked else None, **kwargs)
    return declared

def _without_sbom(*_args, **_kwargs):
    pass

def _wrapped(wrap, **wrap_kwargs):
    def _macro(record, name, checks, **kwargs):
        wrap(name = name, upstream_rule = record, forward_rule = record, srcs = [], checks = checks, **(wrap_kwargs | kwargs))

    return _macro

def _direct(declare):
    def _macro(record, name, checks, **kwargs):
        declare(record, name = name, checks = checks, **kwargs)

    return _macro

def _bench(record, name, checks, **kwargs):
    def _binary(name, **binary_kwargs):
        dx_declare_checked(record, name = name, checks = checks, **binary_kwargs)

    dx_bench_test(name = name, binary_rule = _binary, runner = record, kwargs = {}, **kwargs)

_MACROS = {
    "a binary": _wrapped(dx_wrap_binary, declare_sbom = _without_sbom),
    "a direct library": _direct(dx_declare_library),
    "a library": _wrapped(dx_wrap),
    "a plain rule": _direct(dx_declare_checked),
    "a test": _wrapped(dx_wrap_test),
}

def _tags(declared, name):
    return sorted(declared[name].get("tags") or [])

def _checks(declared):
    """Returns the attributes of the check targets, by target name."""
    return {name: dict(attrs, tags = sorted(attrs["tags"])) for name, attrs in declared.items() if "owner" in attrs}

def _want(owner = "x", target = None, kinds = _KINDS, tags = [], compatible_with = None, owner_compatible_with = None):
    """Returns the attributes the check targets of an owner must have."""
    return {
        owner + "." + kind: {
            "owner": owner,
            "owner_compatible_with": owner_compatible_with,
            "tags": sorted(["dx-check", "dx-" + kind, "manual"] + tags),
            "target": ":" + (target or owner),
            "target_compatible_with": compatible_with,
            "testonly": True,
            "visibility": ["//visibility:private"],
        }
        for kind in kinds
    }

_IOS = {"ios": "99.0"}

_OUTPUT_CASES = [
    ("a library", {}, {"tags": ["dx-check", "dx-output", "manual"], "target": ":x"}),
    ("a library with tags, a visibility and testonly", {"tags": ["gpu"], "testonly": True, "visibility": ["//a:b"]}, {"tags": ["dx-check", "dx-output", "gpu", "manual"], "target": ":x", "testonly": True, "visibility": ["//a:b"]}),
    ("a library with min_os", {"min_os": _IOS}, {"tags": ["dx-check", "dx-output", "manual"], "target": ":x_min_os"}),
    ("a library that turns it off", {"tags": ["no-docs"]}, None),
]

def _output(**kwargs):
    """Returns the attributes of the docs target of a library, with sorted tags, or None without one."""
    declared = {}
    record = _recorder(declared)
    dx_declare_library(record, name = "x", outputs = {"docs": record}, **kwargs)
    attrs = declared.get("x.docs")
    return dict(attrs, tags = sorted(attrs["tags"])) if attrs else None

def _option_holders():
    """Returns the targets of a wrapped library that get its docs_package."""
    declared = {}
    record = _recorder(declared)
    dx_wrap(name = "x", upstream_rule = record, forward_rule = record, srcs = [], outputs = {"docs": record}, docs_package = "p")
    return sorted([name for name, attrs in declared.items() if attrs.get("docs_package") == "p"])

# Why: lists platforms as data and restricts no target.
_LIBRARY_CASES = [
    ("copy the tags of their owner", {"tags": ["gpu", "no-remote"]}, _want(tags = ["gpu", "no-remote"])),
    ("say that the user made the owner manual", {"tags": ["manual"]}, _want(tags = ["dx-manual-owner"])),
    ("replace a manual owner tag the user wrote", {"tags": ["dx-manual-owner"]}, _want()),
    ("leave out a kind the owner turns off", {"tags": ["no-lint"]}, _want(kinds = ["format", "typecheck"], tags = ["no-lint"])),
    ("keep every kind when the owner turns off one linter", {"tags": ["no-lint-pmd"]}, _want(tags = ["no-lint-pmd"])),
    ("are testonly also when their owner is", {"testonly": True}, _want()),
    ("know the platform limit of their owner and carry none of their own", {"target_compatible_with": ["@platforms//:incompatible"]}, _want(owner_compatible_with = ["@platforms//:incompatible"])),
    ("check the library built for its min_os", {"min_os": _IOS, "tags": ["gpu"]}, _want(target = "x_min_os", tags = ["gpu"])),
    ("tell a manual min_os library from one the macro makes manual", {"min_os": _IOS, "tags": ["manual"]}, _want(target = "x_min_os", tags = ["dx-manual-owner"])),
]

_TAG_ERRORS = [
    ("a hand-written owner tag", ["gpu", "dx-has-checks"], "x: remove the tag dx-has-checks; only a macro that declares check targets sets it"),
    ("a no-lint tag for an unknown tool", ["no-lint", "no-lint-pmd", "no-lint-pdm"], "x: the tag no-lint-pdm names no tool that dx knows; write the tool as dx lint prints it in [tool/rule], or use no-lint to skip every linter"),
    ("a tool written with a hyphen", ["no-lint-clang-tidy"], "x: the tag no-lint-clang-tidy names no tool that dx knows; write the tool as dx lint prints it in [tool/rule], or use no-lint to skip every linter"),
    ("a tool with an underscore", ["no-lint-clang_tidy"], None),
    ("a tool that only formats", ["no-lint-rustfmt"], None),
    ("the marker of a private target", ["dx:no-lint-pdm"], None),
    ("a private binary", ["no-lint-pdm", "dx-public-bench", "dx-public-bench_bin"], "bench: the tag no-lint-pdm names no tool that dx knows; write the tool as dx lint prints it in [tool/rule], or use no-lint to skip every linter"),
    ("another tag", ["gpu"], None),
    ("no tags", None, None),
]

def check_targets_tests(name):
    """Checks which check targets the macros declare, their attributes and the tags of their owners."""
    fuzz = {}

    def _fuzz_binary(name, **kwargs):
        record = _recorder(fuzz)
        dx_declare_checked(record, name = name, checks = {kind: record for kind in _KINDS}, **kwargs)
        stub_target(name = name, **kwargs)

    dx_fuzz_test(name = name + "_fuzz", binary_rule = _fuzz_binary, binary_kwargs = {}, tags = ["gpu", "manual"])
    dx_fuzz_test(name = name + "_named_fuzz", binary_rule = _fuzz_binary, binary_kwargs = {}, tags = ["dx-fuzz", "gpu", "manual"])
    dx_fuzz_runner(name = name + "_tagged_fuzz", fuzz = ":" + name + "_fuzz", tags = ["dx-fuzz", "gpu", "manual"])
    fuzz_owner = name + "_fuzz_bin"
    named_owner = name + "_named_fuzz_bin"
    bench = _declared(_bench, tags = ["manual"])
    min_os = _declared(_MACROS["a library"], min_os = _IOS)
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("the check targets of " + what, _want(), _checks(_declared(macro)))
            for what, macro in _MACROS.items()
        ] + [
            expect_equal("the tag of " + what, ["dx-has-checks"], _tags(_declared(macro), "x"))
            for what, macro in _MACROS.items()
        ] + [
            expect_equal("without checks " + what + " gets no check target and no tag", ({}, []), (_checks(_declared(macro, checked = False)), _tags(_declared(macro, checked = False), "x")))
            for what, macro in _MACROS.items()
        ] + [
            expect_equal("the check targets of " + what + " read the target that holds the sources", _want(target = "x_"), _checks(_declared(macro, checked_target = "x_")))
            for what, macro in _MACROS.items()
            if what != "a library"
        ] + [
            expect_equal("the check targets of a library " + what, want, _checks(_declared(_MACROS["a library"], **kwargs)))
            for what, kwargs, want in _LIBRARY_CASES
        ] + [
            expect_equal("the docs target of " + what, want, _output(**kwargs))
            for what, kwargs, want in _OUTPUT_CASES
        ] + [
            expect_equal("the error for " + what, want, dx_owner_tags_error("x", tags))
            for what, tags, want in _TAG_ERRORS
        ] + [
            expect_equal("only the public library holds the options of its outputs", ["x"], _option_holders()),
            expect_equal("the private upstream target gets no owner tag", ["manual"], _tags(_declared(_MACROS["a library"]), "x_upstream")),
            expect_equal("the check targets have the limits that the target with the sources lacks", _want(target = "x_", compatible_with = ["@platforms//:incompatible"]), _checks(_declared(_MACROS["a plain rule"], checked_target = "x_", checks_compatible_with = ["@platforms//:incompatible"]))),
            expect_equal("both targets of a min_os library are owners", (["dx-has-checks", "manual"], ["dx-has-checks"]), (_tags(min_os, "x"), _tags(min_os, "x_min_os"))),
            expect_equal("a fuzz binary leads to its public name", ["dx-has-checks", "dx-public-" + name + "_fuzz", "gpu", "manual"], _tags(fuzz, fuzz_owner)),
            expect_equal("the check targets of the fuzz binaries", _want(owner = fuzz_owner, owner_compatible_with = [], tags = ["dx-manual-owner", "dx-public-" + name + "_fuzz", "gpu"]) | _want(owner = named_owner, owner_compatible_with = [], tags = ["dx-manual-owner", "dx-public-" + name + "_named_fuzz", "gpu"]), _checks(fuzz)),
            expect_equal("dx fuzz does not find a binary whose fuzz test names dx-fuzz itself", ["dx-has-checks", "dx-public-" + name + "_named_fuzz", "gpu", "manual"], _tags(fuzz, named_owner)),
            expect_equal("a fuzz runner has the tags of its fuzz test", ["gpu", "manual"], sorted(native.existing_rule(name + "_fuzz_run")["tags"])),
            expect_equal("dx fuzz does not find a runner whose fuzz test names dx-fuzz itself", ["gpu", "manual"], sorted(native.existing_rule(name + "_tagged_fuzz_run")["tags"])),
            expect_equal("a bench binary leads to its public name", ["dx-has-checks", "dx-public-x", "manual"], _tags(bench, "x_bin")),
            expect_equal("the check targets of a bench binary", _want(owner = "x_bin", tags = ["dx-manual-owner", "dx-public-x"]), _checks(bench)),
        ],
    )
