"""Language-neutral documentation IR shard provider."""

load("//core:platform.bzl", "LIBRARY_MIN_OS_SUFFIX")
load("//core:rlocation.bzl", "repo_relative_path")

visibility(["//tools/..."])

DocsShardInfo = provider(
    doc = "One validated binary documentation IR shard.",
    fields = {
        "groups": "Dict[str, depset[File]]: output groups with what the extractor wrote on the way, for tests.",
        "package": "Package segment of every symbol id.",
        "shard": "The binary DocIr shard file.",
    },
)

def extract_shard_action(ctx, extract_tool, stem, command, shown, flags, inputs):
    """Runs one dx extractor with its (flag, value) pairs and returns the DocIr shard it writes."""
    shard = ctx.actions.declare_file(stem + ".ir.pb")
    args = ctx.actions.args()
    args.add(command)
    for flag, value in flags:
        args.add(flag, value)
    args.add("--out", shard)
    ctx.actions.run(
        executable = extract_tool,
        arguments = [args],
        inputs = inputs,
        outputs = [shard],
        mnemonic = "DxDocs" + "".join([part.capitalize() for part in command.split("_")]),
        toolchain = None,
        progress_message = "Extracting " + shown + " API docs for %{label}",
    )
    return shard

def scratch_path(output, stem, suffix):
    """Returns the path of a directory beside output that is no output itself: the tool of the action makes and removes it."""
    return output.dirname + "/" + stem.rpartition("/")[2] + suffix

DOCS_ATTRS = {"docs_package": attr.string(doc = "Package segment of the symbol ids in the API reference; defaults to the name of the library.")}

def docs_option(ctx, name, default):
    """Returns the docs_<name> option of the library a docs aspect visits, or default when the library leaves it out."""
    return getattr(ctx.rule.attr, "docs_" + name, None) or default

def docs_package(ctx):
    """Returns the package a docs aspect puts in symbol ids: docs_package, else the target's name, or the library's name when the target is its <name>_min_os."""
    package = docs_option(ctx, "package", "")
    if package:
        return package
    name = ctx.label.name
    return name.removesuffix(LIBRARY_MIN_OS_SUFFIX) if getattr(ctx.rule.attr, "sets_min_os", False) else name

def docs_shard_groups(ctx, shard, groups = {}, package = None):
    """Returns the providers of a docs aspect that made shard, which is None when it made none. package is the one in the symbol ids when that is not docs_package. A no-docs tag on the library drops them."""
    if not shard or "no-docs" in ctx.rule.attr.tags:
        return []
    return [
        DocsShardInfo(groups = groups, package = package or docs_package(ctx), shard = shard),
        OutputGroupInfo(dx_results = depset([shard]), dx_docs_shards = depset([shard])),
    ]

def _library_docs_impl(ctx):
    target = ctx.attr._target
    if DocsShardInfo not in target:
        return [DefaultInfo()]
    info = target[DocsShardInfo]
    return [
        DefaultInfo(files = depset([info.shard])),
        OutputGroupInfo(**info.groups),
        info,
    ]

def _library_docs_initializer(target, **kwargs):
    return kwargs | {"target": str(native.package_relative_label(target)).removeprefix("@@")}

def _documented_target(target):
    """Returns the library for the private attribute, which passes no validations on."""
    return Label("@@" + target)

def docs_rule(docs_aspect):
    """Makes the rule of the <name>.docs targets of one language, which build the API reference of a library with docs_aspect."""
    return rule(
        implementation = _library_docs_impl,
        initializer = _library_docs_initializer,
        doc = "Builds the API reference of a library.",
        attrs = {
            "target": attr.string(doc = "The label of the library to document.", mandatory = True),
            "_target": attr.label(aspects = [docs_aspect], default = _documented_target),
        },
    )

def srcs_manifest_line(exec_path, rel, generated):
    """Returns one tab-separated srcs manifest line."""
    return exec_path + "\t" + rel + "\t" + ("1" if generated else "0") + "\n"

def srcs_manifest(ctx, stem, files):
    """Writes the sorted srcs manifest of files and returns it."""
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join(sorted([
        srcs_manifest_line(f.path, repo_relative_path(f.short_path), not f.is_source)
        for f in files
    ])))
    return manifest

def srcs_manifest_row(file):
    """Returns the srcs manifest row of one file without its newline, for Args.add_all map_each."""
    return srcs_manifest_line(file.path, repo_relative_path(file.short_path), not file.is_source)[:-1]

DirectSrcsInfo = provider(
    doc = "The srcs one library lists itself, read through its public forwarder.",
    fields = {
        "plugins": "bool: whether the library runs annotation processors.",
        "srcs": "List[File]: the library's direct srcs.",
    },
)

def _direct_srcs_aspect_impl(_target, ctx):
    return [DirectSrcsInfo(
        srcs = list(getattr(ctx.rule.files, "srcs", [])),
        plugins = bool(getattr(ctx.rule.attr, "plugins", [])),
    )]

direct_srcs_aspect = aspect(
    doc = "Reads the direct srcs of a library, through its public forwarder.",
    implementation = _direct_srcs_aspect_impl,
)

def direct_srcs(lib, extensions):
    """Returns the direct srcs of lib whose extension is in extensions."""
    return [f for f in lib[DirectSrcsInfo].srcs if f.extension in extensions]
