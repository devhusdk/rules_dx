"""Analysis test that a crate gets its proc macros from the exec configuration and its other deps from the target configuration only."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

_ExecDepsInfo = provider(doc = "Labels a crate lists in proc_macro_deps.", fields = {"labels": "The proc_macro_deps labels."})

def _exec_deps_aspect_impl(_target, ctx):
    return [_ExecDepsInfo(labels = [str(dep.label) for dep in ctx.rule.attr.proc_macro_deps])]

_exec_deps_aspect = aspect(implementation = _exec_deps_aspect_impl, doc = "Reports the proc_macro_deps of the target under test.")

_MACROS = ["proc_macro_exec_dx", "proc_macro_exec_upstream"]

def _impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, [], target[_ExecDepsInfo].labels, "deps are copied into the exec-configured proc_macro_deps")
    rustc = [a for a in analysistest.target_actions(env) if a.mnemonic == "Rustc"]
    asserts.equals(env, 1, len(rustc), "want one Rustc action")
    if len(rustc) == 1:
        crates = {}
        for f in rustc[0].inputs.to_list():
            if f.extension in ("dll", "dylib", "rlib", "rmeta", "so") and f.short_path.startswith("rust/tests/fixtures/proc_macro_exec/"):
                crates[f.basename.split("-")[0].removeprefix("lib")] = f.root.path
        asserts.equals(env, sorted(_MACROS + ["proc_macro_exec_plain"]), sorted(crates.keys()))
        for crate, root in crates.items():
            asserts.equals(env, crate in _MACROS, "-exec" in root, "{} is built in {}".format(crate, root))
    return analysistest.end(env)

_proc_macro_exec_test = analysistest.make(_impl, extra_target_under_test_aspects = [_exec_deps_aspect])

def proc_macro_exec_test(name, size, **kwargs):
    """Fails when the fixture crate builds a dep in the exec configuration that is not one of its proc macros."""
    _proc_macro_exec_test(name = name, target_under_test = "//rust/tests/fixtures/proc_macro_exec:user", size = size, **kwargs)
