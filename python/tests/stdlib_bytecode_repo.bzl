"""An interpreter repository as Python leaves it after it imported uncompiled modules."""

visibility("private")

def _used_interpreter_impl(rctx):
    root = rctx.path(rctx.attr.interpreter).dirname
    [version] = [
        entry.basename.removeprefix("python")
        for entry in root.get_child("lib").readdir()
        if entry.basename.startswith("python3.")
    ]
    stdlib = "lib/python" + version
    tag = "cpython-" + version.replace(".", "")
    written = []
    for source in rctx.attr.imported:
        directory, _, name = (stdlib + "/" + source).rpartition("/")
        written.append("{}/__pycache__/{}.{}.pyc".format(directory, name.removesuffix(".py"), tag))
    copied = {"": None}
    for path in written:
        parts = path.split("/")
        for end in range(1, len(parts)):
            copied["/".join(parts[:end])] = None
    for directory in copied:
        for entry in root.get_child(directory).readdir() if directory else root.readdir():
            path = directory + "/" + entry.basename if directory else entry.basename
            if path in written:
                fail("{} already has bytecode".format(path))
            if path not in copied:
                rctx.symlink(entry, path)
    for path in written:
        rctx.file(path, "written by an import")
    return rctx.repo_metadata(reproducible = True)

used_interpreter = repository_rule(
    implementation = _used_interpreter_impl,
    doc = "Links an interpreter repository and adds the bytecode that importing uncompiled modules writes into it.",
    attrs = {
        "imported": attr.string_list(mandatory = True, doc = "Standard library sources without bytecode, below the standard library."),
        "interpreter": attr.label(mandatory = True, doc = "The BUILD file of the interpreter repository."),
    },
)
