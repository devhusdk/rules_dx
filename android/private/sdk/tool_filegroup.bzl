"""BUILD text exposing one tool of an Android SDK archive."""

visibility("private")

def tool_filegroup(name, path, data):
    """Returns one filegroup exposing a tool and the files it loads."""
    lines = [
        "filegroup(",
        '    name = "%s",' % name,
        '    srcs = ["extracted/%s"],' % path,
    ]
    if len(data) > 0:
        lines.append("    data = [")
        lines.extend(['        "extracted/%s",' % lib for lib in data])
        lines.append("    ],")
    lines.extend([
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])
    return lines
