"""Constructors for quality tool rows: tool(), row(), config() and severity()."""

visibility(["//ansible/...", "//bicep/...", "//cc/...", "//cloudformation/...", "//cmake/...", "//core/...", "//d/...", "//dart/...", "//dockerfile/...", "//dotnet/...", "//erlang/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kubernetes/...", "//lua/...", "//make/...", "//ocaml/...", "//perl/...", "//powershell/...", "//python/...", "//rego/...", "//ruby/...", "//rust/...", "//sql/...", "//swift/...", "//terraform/...", "//zig/..."])

QUALITY_CRATES_UNSUPPORTED = {"windows_arm64": "rules_dx builds it for Windows x86_64 only; a Windows arm64 build is untested"}

ROW_PLATFORMS = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]

def row(state = "supported", transport = "batched", context = "owned", platforms = ROW_PLATFORMS, **fields):
    """Returns one support record on every platform unless platforms narrows it; tool() adds the id."""
    return dict(fields, state = state, transport = transport, context = context, platforms = platforms)

def config(
        suffixes = [],
        files = [],
        ext = "",
        shared = False,
        config_dir = "",
        comment = "",
        pyproject_table = "",
        extras = [],
        references = [],
        kind = "file",
        ships_config = False,
        binds_base = None,
        stage_native = False,
        config_source = "dx",
        family = "",
        extensions = [],
        init_order = 0,
        suppressions = [],
        suppression_extensions = [],
        rule_keys = []):
    """Returns a tool's config metadata."""
    if binds_base == None:
        binds_base = ships_config and kind == "file"
    if binds_base and (kind != "file" or not ships_config):
        fail("config: binds_base needs a ships_config tool of kind file")
    return struct(
        comment = comment,
        ext = ext,
        extensions = extensions,
        extras = extras,
        family = family,
        files = files,
        init_order = init_order,
        kind = kind,
        pyproject_table = pyproject_table,
        references = references,
        rule_keys = rule_keys,
        shared = shared,
        stage_native = stage_native,
        suffixes = suffixes,
        suppression_extensions = suppression_extensions,
        suppressions = suppressions,
        ships_config = ships_config,
        binds_base = binds_base,
        config_dir = config_dir,
        config_source = config_source,
    )

_NO_CONFIG = config(kind = "none")

_LEVELS = ["error", "warning", "info"]

def severity(default = None, categories = {}, floor = None):
    """Returns a tool's severity map, applied once after its parser has run."""
    for level in [default, floor] + categories.values():
        if level != None and level not in _LEVELS:
            fail("severity level %r is not one of %s" % (level, _LEVELS))
    return struct(categories = categories, default = default, floor = floor)

_NO_SEVERITY = severity()

def is_canonical_token(text):
    """Reports whether a token uses the canonical alphabet."""
    if text == "":
        return False
    for c in text.elems():
        if c not in "abcdefghijklmnopqrstuvwxyz0123456789_":
            return False
    return True

def tool(id, adapters, support = [], config = _NO_CONFIG, severity = _NO_SEVERITY, concerns = {}):
    """Returns one tool: adapters per capability, support records, and concerns not named after the capability."""
    for capability, concern in concerns.items():
        if capability not in adapters or not is_canonical_token(concern):
            fail("tool %s: concerns %s=%s needs an adapter capability and a canonical concern" % (id, capability, concern))
    return struct(
        adapters = adapters,
        concerns = {capability: concerns.get(capability, capability) for capability in adapters},
        config = config,
        id = id,
        severity = severity,
        support = [dict(record, tool = id) for record in support],
    )
