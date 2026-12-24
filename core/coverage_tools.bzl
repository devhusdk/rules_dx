"""Tools that a test rule resolves under `bazel coverage` only, so that a plain build neither fetches nor configures them."""

visibility("//...")

_COVERAGE_ON = Label("//core:coverage_on")

def coverage_tool(label, cfg = "target", executable = True, allow_files = None, doc = "Set under coverage only."):
    """Returns one coverage tool. label must be public: Bazel checks it against the package of the test."""
    return struct(
        attr = attr.label(allow_files = allow_files, cfg = cfg, doc = doc, executable = executable),
        label = label,
    )

def coverage_tool_attrs(tools):
    """Returns the rule attributes of tools, a dict from attribute name to coverage_tool."""
    return {name: tool.attr for name, tool in tools.items()}

def coverage_tools_initializer(tools):
    """Returns the rule initializer that sets the attributes of tools under coverage and leaves them None otherwise."""

    # Why: an attribute default cannot hold a select(), and an alias cannot decide because the exec and no-coverage configurations of these edges have coverage off.
    values = {
        name: select({
            _COVERAGE_ON: tool.label,
            "//conditions:default": None,
        })
        for name, tool in tools.items()
    }

    def _initializer(**kwargs):
        return values | kwargs

    return _initializer
