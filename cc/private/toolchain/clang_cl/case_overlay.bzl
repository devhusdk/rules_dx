"""Writes a case-insensitive Clang VFS overlay from the declared paths of directories."""

load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")

visibility(["//cc/tests"])

_MAX_STEPS = 1 << 30

def _preferred_entries(directory):
    by_folded_name = {}
    for name in directory.entries:
        by_folded_name.setdefault(name.lower(), []).append(name)
    preferred = []
    for folded_name, names in sorted(by_folded_name.items()):
        if len(names) > 1 and folded_name not in names:
            fail("{}: ambiguous case-insensitive entries {}".format(directory.path, ", ".join(sorted(names))))
        name = names[0] if len(names) == 1 else folded_name
        preferred.append((name, directory.entries[name]))
    return preferred

def _file_text(name, file, indent, end):
    return "\n".join([
        indent + "{",
        indent + "  \"type\": \"file\",",
        indent + "  \"name\": {},".format(json.encode(name)),
        indent + "  \"external-contents\": {}".format(json.encode(file.path)),
        indent + "}" + end,
    ])

def overlay_root(directory):
    """Returns the overlay entry of a directory and everything below it, with the lowercase name where names differ only in case."""
    text = []
    pending = [(directory.path, directory, "    ", "")]
    for _ in range(_MAX_STEPS):
        if not pending:
            break
        name, entry, indent, end = pending.pop()
        if entry == None:
            text.append(name)
            continue
        if type(entry) == "File":
            if entry.is_directory:
                fail("{}: tree artifact {} has no file paths to list".format(entry.owner, entry.path))
            text.append(_file_text(name, entry, indent, end))
            continue
        text.append("\n".join([
            indent + "{",
            indent + "  \"type\": \"directory\",",
            indent + "  \"name\": {},".format(json.encode(name)),
            indent + "  \"contents\": [",
        ]))
        pending.append(("{0}  ]\n{0}}}{1}".format(indent, end), None, "", ""))
        end = ""
        for child_name, child in reversed(_preferred_entries(entry)):
            pending.append((child_name, child, indent + "    ", end))
            end = ","
    return "\n".join(text)

def _case_overlay_impl(ctx):
    output = ctx.actions.declare_file(ctx.label.name + ".yaml")
    content = ctx.actions.args()
    content.set_param_file_format("multiline")
    content.add("{\n  \"version\": 0,\n  \"case-sensitive\": false,\n  \"roots\": [")
    content.add_joined(
        sorted([root[DirectoryInfo] for root in ctx.attr.roots], key = lambda directory: directory.path),
        map_each = overlay_root,
        join_with = ",\n",
    )
    content.add("  ]\n}")
    ctx.actions.write(output, content)
    return [DefaultInfo(files = depset([output]))]

case_overlay = rule(
    implementation = _case_overlay_impl,
    doc = "Writes the overlay from paths alone, so the files of the roots are not inputs of the action.",
    attrs = {
        "roots": attr.label_list(
            allow_empty = False,
            doc = "Directories whose files are found by names in any case.",
            mandatory = True,
            providers = [DirectoryInfo],
        ),
    },
)
