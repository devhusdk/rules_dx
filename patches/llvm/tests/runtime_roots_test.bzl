"""Tests that runtimes built for two platforms of one name or of other runtime constraints get an output root each, that runtimes of one runtime platform, import libraries and the ASan symbolizers of newer glibc versions share one, and that few actions make the import libraries, each from its own definition."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

RuntimeRootsInfo = provider(
    doc = "Output roots of the files of each runtime.",
    fields = {"roots": "List with the sorted output roots of each runtime."},
)

def _runtime_roots_impl(ctx):
    return [RuntimeRootsInfo(roots = [
        sorted({file.root.path: None for file in runtime[DefaultInfo].files.to_list()}.keys())
        for runtime in ctx.attr.runtimes
    ])]

runtime_roots = rule(
    implementation = _runtime_roots_impl,
    doc = "Reports the output roots of each runtime.",
    attrs = {"runtimes": attr.label_list(doc = "Runtimes to report.", mandatory = True)},
)

def _symbolizer_roots_aspect_impl(target, ctx):
    if ctx.rule.kind == "platform_transition_filegroup":
        return [RuntimeRootsInfo(roots = [root for symbolizer in ctx.rule.attr.srcs for root in symbolizer[RuntimeRootsInfo].roots])]
    return [RuntimeRootsInfo(roots = [
        sorted({file.root.path: None for file in action.inputs.to_list() if file.extension == "a"}.keys())
        for action in target.actions
        if action.mnemonic == "InternalizeSymbolizerBitcode"
    ])]

_symbolizer_roots_aspect = aspect(
    implementation = _symbolizer_roots_aspect_impl,
    attr_aspects = ["srcs"],
)

def _symbolizer_roots_impl(ctx):
    return [RuntimeRootsInfo(roots = [
        root
        for symbolizer in ctx.attr.symbolizers
        for root in symbolizer[RuntimeRootsInfo].roots
    ])]

symbolizer_roots = rule(
    implementation = _symbolizer_roots_impl,
    doc = "Reports the output roots of the archives in each ASan symbolizer.",
    attrs = {"symbolizers": attr.label_list(aspects = [_symbolizer_roots_aspect], doc = "Symbolizers to report.", mandatory = True)},
)

def _runtime_roots_test_impl(env, target):
    roots = target[RuntimeRootsInfo].roots
    asserts.true(env, all(roots), "a runtime has no outputs: " + repr(roots))
    every = [root for runtime in roots for root in runtime]
    asserts.equals(env, len(every), len({root: None for root in every}), "runtimes share an output root: " + repr(roots))

runtime_roots_test = target_test(_runtime_roots_test_impl)

runtime_roots_macos_test = target_test(
    _runtime_roots_test_impl,
    config_settings = {"//command_line_option:macos_minimum_os": "14.0"},
)

def _shared_roots_test_impl(env, target):
    roots = target[RuntimeRootsInfo].roots
    asserts.true(env, all(roots), "a runtime has no outputs: " + repr(roots))
    asserts.equals(env, [roots[0]] * len(roots), roots, "runtimes are built once per consumer")

shared_roots_test = target_test(_shared_roots_test_impl)

BatchesInfo = provider(
    doc = "Actions that make import libraries.",
    fields = {"batches": "Depset of structs with the script, the definitions and the libraries of each action."},
)

def _batches_aspect_impl(target, ctx):
    actions = [action for action in target.actions if action.mnemonic == "MingwImportLibraries"]
    scripts = [action for action in target.actions if action.content] if actions else []
    transitive = []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and BatchesInfo in dep:
                transitive.append(dep[BatchesInfo].batches)
    return [BatchesInfo(batches = depset([
        struct(
            definitions = tuple(sorted([file.path for file in action.inputs.to_list() if file.extension == "def"])),
            libraries = tuple(sorted([file.path for file in action.outputs.to_list()])),
            script = "".join([script.content for script in scripts]),
            script_extensions = tuple([file.extension for script in scripts for file in script.outputs.to_list()]),
        )
        for action in actions
    ], transitive = transitive))]

_batches_aspect = aspect(
    implementation = _batches_aspect_impl,
    apply_to_generating_rules = True,
    attr_aspects = ["*"],
)

def _import_library_batches_impl(ctx):
    return [BatchesInfo(batches = depset(transitive = [
        library[BatchesInfo].batches
        for library in ctx.attr.libraries
    ]))]

import_library_batches = rule(
    implementation = _import_library_batches_impl,
    doc = "Reports the actions that make the import libraries.",
    attrs = {"libraries": attr.label_list(aspects = [_batches_aspect], doc = "Import libraries to report.", mandatory = True)},
)

def _calls(script):
    calls = []
    for line in script.splitlines():
        words = line.replace("'", "").replace("\"", "").split(" ")
        if "-d" in words:
            calls.append((words[words.index("-d") + 1], words[words.index("-l") + 1]))
    return calls

def _batches_test_impl(env, target, extension):
    batches = target[BatchesInfo].batches.to_list()
    asserts.true(env, len(batches) in range(1, 20), "{} actions make the import libraries".format(len(batches)))
    libraries = 0
    for batch in batches:
        calls = _calls(batch.script)
        libraries += len(calls)
        asserts.equals(env, (extension,), batch.script_extensions)
        asserts.equals(env, list(batch.definitions), sorted([definition for definition, _ in calls]))
        asserts.equals(env, list(batch.libraries), sorted([library for _, library in calls]))
        for definition, library in calls:
            name = definition.split("/")[-1].removesuffix(".def")
            asserts.equals(env, "lib{}.a".format(name), library.split("/")[-1])
    asserts.true(env, libraries > 1000, "only {} import libraries".format(libraries))

def _unix_batches_test_impl(env, target):
    _batches_test_impl(env, target, "sh")

def _windows_batches_test_impl(env, target):
    _batches_test_impl(env, target, "bat")

unix_batches_test = target_test(_unix_batches_test_impl)

windows_batches_test = platform_target_test(
    _windows_batches_test_impl,
    config_settings = {"//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:windows_x86_64_no_msvc"))]},
)
