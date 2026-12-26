"""Analysis tests for the platforms and emitters the OCaml targets accept."""

load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")
load("//ocaml/private:defs.bzl", "OCAML_COMPATIBLE_WITH", "OCAML_EMITTER_FLAG")
load("//ocaml/private:kwargs.bzl", "OCAML_NATIVE_COMPATIBLE_WITH")

visibility("private")

def _make(platform, emitter):
    return gate_test_rule({
        "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
        OCAML_EMITTER_FLAG: emitter,
    })

_linux_x86_64_sys_test = _make("linux_x86_64", "sys")

_windows_arm64_sys_test = _make("windows_arm64", "sys")

_windows_arm64_vm_test = _make("windows_arm64", "vm")

_windows_x86_64_sys_test = _make("windows_x86_64", "sys")

_CASES = [
    ("linux_x86_64_sys", _linux_x86_64_sys_test, [], []),
    ("windows_arm64_sys", _windows_arm64_sys_test, unsupported("ocaml_native"), unsupported("ocaml_native")),
    ("windows_arm64_vm", _windows_arm64_vm_test, [], unsupported("ocaml_native")),
    ("windows_x86_64_sys", _windows_x86_64_sys_test, [], []),
]

def ocaml_gate_tests(name):
    """Checks that a cell without native code takes bytecode only, and that dune targets need native code."""
    gate_probe(name = name + "_target", gate = OCAML_COMPATIBLE_WITH, tags = ["manual"])
    gate_probe(name = name + "_dune", gate = OCAML_NATIVE_COMPATIBLE_WITH, tags = ["manual"])
    tests = []
    for case, test, target, dune in _CASES:
        for probe, expected in [("target", target), ("dune", dune)]:
            test_name = "{}_{}_on_{}".format(name, probe, case)
            test(name = test_name, size = "small", target_under_test = ":{}_{}".format(name, probe), expected = expected)
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
