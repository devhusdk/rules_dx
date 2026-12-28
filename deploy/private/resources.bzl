"""Logical-path resource collections with optional declared processing."""

load("//core/testing:providers.bzl", "DxSubjectInfo", "display_label")
load(":validate_resources.bzl", "resource_mapping_error", "resource_path_error")

visibility(["//deploy/tests/fixtures/consumer_archive", "//deploy/tests/fixtures/program_runfiles"])

DxResourcesInfo = provider(
    doc = "Staged resource identity for dx resource consumers.",
    fields = {
        "paths": "List of Strings: staged logical paths, sorted.",
        "processor": "String: processor label text or empty when staged directly.",
    },
)

def _dx_resources_impl(ctx):
    """Stages one file per logical path, optionally through a declared processor."""
    entries = []
    for target in ctx.attr.mappings:
        logical = ctx.attr.mappings[target]
        path_error = resource_path_error(logical)
        if path_error != "":
            fail("resources " + str(ctx.label) + ": invalid path '" + logical +
                 "' from " + display_label(target.label) + ": " + path_error)
        entries.append((target, logical))
    if len(entries) == 0:
        fail("resources " + str(ctx.label) + ": mappings must not be empty")
    mapping_error = resource_mapping_error([entry[1] for entry in entries])
    if mapping_error != "":
        fail("resources " + str(ctx.label) + ": " + mapping_error)
    by_path = {}
    for entry in entries:
        by_path[entry[1]] = entry[0]
    ordered = sorted(by_path.keys())
    processor = None
    processor_text = ""
    if ctx.attr.processor:
        exe = ctx.attr.processor[DefaultInfo].files_to_run.executable
        if exe == None:
            fail("resources " + str(ctx.label) + ": processor " +
                 display_label(ctx.attr.processor.label) + " has no executable")
        processor = exe
        processor_text = display_label(ctx.attr.processor.label)
    staged = []
    sources = []
    for logical in ordered:
        target = by_path[logical]
        files = target[DefaultInfo].files.to_list()
        if len(files) == 0:
            fail("resources " + str(ctx.label) + ": " + display_label(target.label) +
                 " provides no files")
        if len(files) != 1:
            fail("resources " + str(ctx.label) + ": " + display_label(target.label) +
                 " must provide exactly one file")
        src = files[0]
        sources.append(src)
        out = ctx.actions.declare_file(ctx.label.name + "/" + logical)
        if processor == None:
            ctx.actions.symlink(output = out, target_file = src)
        else:
            tool_runfiles = ctx.attr.processor[DefaultInfo].default_runfiles.files
            ctx.actions.run(
                executable = processor,
                inputs = depset([src], transitive = [tool_runfiles]),
                outputs = [out],
                arguments = ctx.attr.processor_args + [src.path, out.path],
                mnemonic = "DxResources",
                progress_message = "Dx stage resource %{label}",
            )
        staged.append(out)
    return [
        DefaultInfo(
            files = depset(staged),
            runfiles = ctx.runfiles(files = staged + sources),
        ),
        DxResourcesInfo(paths = ordered, processor = processor_text),
        DxSubjectInfo(fields = {
            "count": str(len(ordered)),
            "paths": ",".join(ordered),
            "processor": processor_text,
        }),
    ]

resources = rule(
    implementation = _dx_resources_impl,
    doc = "Stages one file per logical path, optionally through a processor.",
    attrs = {
        "mappings": attr.label_keyed_string_dict(
            doc = "Maps each source file label to its logical staged path.",
            allow_files = True,
        ),
        "processor": attr.label(
            doc = "Optional executable run to stage each mapped file.",
            cfg = "exec",
            executable = True,
        ),
        "processor_args": attr.string_list(
            doc = "Extra arguments passed to the processor before its paths.",
        ),
    },
)
