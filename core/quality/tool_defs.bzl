"""Constructors for quality tool rows: tool(), row(), config(), severity() and what a tool's suppression markers are."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")

visibility(["//ansible/...", "//bicep/...", "//cc/...", "//cloudformation/...", "//cmake/...", "//core/...", "//d/...", "//dart/...", "//dockerfile/...", "//dotnet/...", "//erlang/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kubernetes/...", "//lua/...", "//make/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//rego/...", "//ruby/...", "//rust/...", "//sql/...", "//swift/...", "//terraform/...", "//tools/...", "//zig/..."])

QUALITY_CRATES_UNSUPPORTED = {"windows_arm64": "rules_dx builds it for Windows x86_64 only; a Windows arm64 build is untested"}

def row(state = "supported", transport = "batched", context = "owned", platforms = HOST_PLATFORMS, **fields):
    """Returns one support record on every platform unless platforms narrows it; tool() adds the id."""
    unknown = [platform for platform in platforms if platform not in HOST_PLATFORMS]
    if unknown:
        fail("row: platforms outside HOST_PLATFORMS: %s" % ", ".join(unknown))
    return dict(fields, state = state, transport = transport, context = context, platforms = platforms)

def config(
        suffixes = [],
        files = [],
        beside = [],
        ext = "",
        config_dir = "",
        comment = "",
        extend_base = "",
        base_file = "",
        base_files = [],
        root_name = "",
        root_only = False,
        root_key = "",
        pyproject_table = "",
        references = [],
        companions = {},
        refused = {},
        provided = [],
        kind = "file",
        ships_config = False,
        binds_base = None,
        stage_native = False,
        config_source = "dx",
        family = "",
        extensions = [],
        init_order = 0,
        rule_keys = [],
        config_rule = "",
        lists_findings = False,
        unread = [],
        format_needs_config = False,
        nearest = False,
        sets_layout = ""):
    """Returns a tool's config metadata; beside lists the files that the tool takes next to its config and no config names, such as a baseline, companions maps an npm package that a JavaScript config imports to the packages it loads and does not declare, of which dx binds the first one present, base_file and the base_files it needs are paths in the tool's shipped config folder, root_only is for a tool that reads one config per run, root_key is the key by which a tool tells its root config, from whose folder it matches paths, provided lists the references that dx or the tool itself supplies, a folder with a slash at its end, refused maps the specs of refused_settings() to the reason why dx cannot follow such a setting, config_rule names the rule that a root BUILD file wraps the config in to give it dependencies, lists_findings marks a config that quotes the text its tool reports, so the tool never checks it, unread lists the root files the plain tool reads and dx does not, and format_needs_config marks a formatter that can change what a file renders, so it formats only targets that have a config of the tool, and nearest marks a tool that runs on the config closest above each file, so a config in a folder is bound too: dx passes that config, or a stage_native tool finds it itself, and sets_layout names the family whose layout a root config of this tool decides, so dx does not format it unless the user owns a config of its formatter."""
    if binds_base == None:
        binds_base = ships_config and kind == "file"
    if binds_base and (kind != "file" or not ships_config):
        fail("config: binds_base needs a ships_config tool of kind file")
    if extend_base and not binds_base:
        fail("config: extend_base needs a tool with a base")
    if base_files and not base_file:
        fail("config: base_files needs a base_file")
    return struct(
        base_file = base_file,
        base_files = base_files,
        beside = beside,
        comment = comment,
        config_rule = config_rule,
        ext = ext,
        extend_base = extend_base,
        extensions = extensions,
        family = family,
        format_needs_config = format_needs_config,
        files = files,
        init_order = init_order,
        kind = kind,
        lists_findings = lists_findings,
        nearest = nearest,
        sets_layout = sets_layout,
        provided = provided,
        pyproject_table = pyproject_table,
        references = references,
        companions = companions,
        refused = refused,
        root_key = root_key,
        root_name = root_name,
        root_only = root_only,
        rule_keys = rule_keys,
        stage_native = stage_native,
        suffixes = suffixes,
        ships_config = ships_config,
        binds_base = binds_base,
        config_dir = config_dir,
        config_source = config_source,
        unread = unread,
    )

_NO_CONFIG = config(kind = "none")

def applies_in_folder(config):
    """Returns whether a tool's config in a folder applies to the files below that folder."""
    return (config.extend_base or config.nearest or config.kind == "flags") and not config.root_only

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

def _suppressions(accepts = [], guard = "", ignores = [], markers = [], unguarded = ""):
    return struct(accepts = accepts, guard = guard, ignores = ignores, markers = markers, unguarded = unguarded)

NO_MARKERS = _suppressions()

_FORM_LISTS = ["accepts", "ignores"]

_PLACES = ["line_above", "line_end"]

_BESIDES = ["above", "around"]

def _ignore(texts = [], suffixes = [], pattern = "", reason = "", template = "", beside = "", enforced_by = "", place = "", never = [], never_errors = False, separator = ""):
    return struct(beside = beside, enforced_by = enforced_by, never = never, never_errors = never_errors, pattern = pattern, place = place, reason = reason, separator = separator, suffixes = suffixes, template = template, texts = texts)

def ignore(texts, suffixes, pattern = "", reason = "", template = "", beside = "", enforced_by = "", place = "", never = []):
    """Returns one form of a tool's ignore, found by its texts, or by pattern where a text says too little: a finding, unless words follow what the reason regex matches after the marker or stand in the group named reason, or the rule enforced_by already reports it. A text that starts with @, # or - is code and has to start its line or syntax node. A pattern that begins before the marker names it with the group marker. RULE_NAME matches one rule, and not the word all. With beside, the reason regex matches the rules that the ignore names, and the reason is a comment: the whole line above, or with around also one after the ignore on its line. With a place, dx check --accept-existing writes the template there, except for the rules in never."""
    if not texts or "" in texts or not suffixes or "" in suffixes:
        fail("ignore: name the texts and the file name endings")
    if bool(reason) != bool(template) or (reason and enforced_by):
        fail("ignore: %s needs both a reason and a template, or neither, and none with enforced_by" % texts)
    if beside and (beside not in _BESIDES or "\n" not in template or place):
        fail("ignore: %s needs a beside of %s, a template with the comment on its own line, and no place" % (texts, _BESIDES))
    if place and (place not in _PLACES or not template):
        fail("ignore: %s needs a template and a place of %s" % (texts, _PLACES))
    if never and not place:
        fail("ignore: %s names rules in never, but no place" % texts)
    return _ignore(beside = beside, enforced_by = enforced_by, never = never, pattern = pattern, place = place, reason = reason, suffixes = suffixes, template = template, texts = texts)

def markers(ignores):
    """Returns the declaration of a tool whose ignores ast_grep checks, with every form of them."""
    if not ignores:
        fail("markers: name the ignores")
    return _suppressions(ignores = ignores)

RULE_NAME = "(?:[\\w&&[^a]][\\w-]*|a(?:[-\\w&&[^l]][\\w-]*)?|al(?:[-\\w&&[^l]][\\w-]*)?|all[\\w-]+)"

def own_guard(rule, template = "", place = "", separator = "", never = [], never_errors = False):
    """Returns the declaration of a tool whose suppression markers a rule already reports, with that rule. With a template and a place, dx check --accept-existing writes the template there, with separator between its rules, except for the rules in never, and with never_errors for errors. A template that ends in {rule} ({reason}) repeats that part for each finding."""
    if not rule:
        fail("own_guard: name the rule")
    if bool(template) != bool(place) or ((separator or never or never_errors) and not template) or (place and place not in _PLACES):
        fail("own_guard: %s needs both a template and a place of %s, or neither" % (rule, _PLACES))
    return _suppressions(accepts = [_ignore(never = never, never_errors = never_errors, place = place, separator = separator, template = template)] if template else [], guard = rule)

def unguarded(texts, why):
    """Returns the markers of a tool that nothing reports, and why."""
    if not texts or not why:
        fail("unguarded: name the texts and say why")
    return _suppressions(markers = texts, unguarded = why)

LAYOUT_ONLY = "The marker keeps the layout of a block and hides no finding."

def tool(id, adapters, suppressions, support = [], config = _NO_CONFIG, severity = _NO_SEVERITY, concerns = {}, unsafe_fixes = False):
    """Returns one tool: adapters per capability, how its suppression markers are guarded, support records, concerns not named after the capability, and whether its lint has fixes that only dx --unsafe applies."""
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
        suppressions = suppressions,
        unsafe_fixes = unsafe_fixes,
    )

def _changed(fields, defaults):
    """Returns the fields whose value differs from defaults."""
    return {name: value for name, value in fields.items() if name not in defaults or defaults[name] != value}

def _fields(value):
    """Returns a struct's fields as a dict."""
    return {name: getattr(value, name) for name in dir(value)}

def pack_tool(tool):
    """Returns a tool as JSON values, without the fields that hold their default; unpack_tool() puts those back."""
    optional = {
        "concerns": _changed(tool.concerns, {capability: capability for capability in tool.adapters}),
        "config": _changed(_fields(tool.config), _fields(_NO_CONFIG)),
        "severity": _changed(_fields(tool.severity), _fields(_NO_SEVERITY)),
        "support": [_changed(record, row(tool = tool.id)) for record in tool.support],
        "suppressions": _changed(_fields(tool.suppressions) | {name: [_changed(_fields(form), _fields(_ignore())) for form in getattr(tool.suppressions, name)] for name in _FORM_LISTS}, _fields(NO_MARKERS)),
        "unsafe_fixes": tool.unsafe_fixes,
    }
    return {"adapters": tool.adapters, "id": tool.id} | {name: value for name, value in optional.items() if value}

def unpack_tool(packed):
    """Returns the tool that pack_tool() packed."""
    suppressions = packed.get("suppressions", {})
    return struct(
        adapters = packed["adapters"],
        concerns = {capability: capability for capability in packed["adapters"]} | packed.get("concerns", {}),
        config = struct(**(_fields(_NO_CONFIG) | packed.get("config", {}))),
        id = packed["id"],
        severity = struct(**(_fields(_NO_SEVERITY) | packed.get("severity", {}))),
        support = [row(tool = packed["id"]) | record for record in packed.get("support", [])],
        suppressions = struct(**(_fields(NO_MARKERS) | suppressions | {name: [_ignore(**form) for form in suppressions.get(name, [])] for name in _FORM_LISTS})),
        unsafe_fixes = packed.get("unsafe_fixes", False),
    )
