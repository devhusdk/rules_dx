"""The toolchain() targets that the toolchains block of a lang.json describes."""

visibility("//...")

def _union(*lists):
    found = {}
    for labels in lists:
        for label in labels:
            found[label] = True
    return found.keys()

def _platform_names(spec, main):
    own = spec.get("platforms")
    inherited = main.get("platforms") if main else None
    if own == None:
        return inherited
    return own or None

def _kind(lang, spec, main):
    side = spec.get("side", "exec")
    name = spec.get("name", "") if main else ""
    prefix = "{}_{}".format(side, name) if name else side
    return struct(
        label = name,
        bare = prefix if name else lang,
        prefix = prefix,
        side = side,
        type = spec["type"],
        target = spec["target"],
        settings = spec.get("target_settings", main["target_settings"] if main else []),
        platforms = _platform_names(spec, main),
        all_pairs = spec.get("pairs") == "all",
        cross = spec.get("cross", []),
        libc = spec.get("libc", []),
        variants = spec.get("variants", {}),
        os_constraints = spec.get("constraints", {}).get("os", {}),
    )

def _kinds(lang, spec):
    main = {"platforms": spec.get("platforms"), "target_settings": spec.get("target_settings", [])}
    return [_kind(lang, spec, None)] + [_kind(lang, extra, main) for extra in spec.get("extra", [])]

def _kind_error(lang, spec, kind, platforms):
    if spec.get("platforms") == [] and not kind.label:
        return "{}: toolchains platforms is empty".format(lang)
    if kind.side != "both" and (kind.all_pairs or kind.cross):
        return "{}: toolchains pairs and cross need side both".format(lang)
    if kind.platforms == None:
        for used, what in [(kind.all_pairs or kind.cross, "pairs or cross"), (kind.libc, "libc"), (kind.os_constraints, "constraints")]:
            if used:
                return "{}: toolchains {} needs platforms".format(lang, what)
    for name in (kind.platforms or []) + [name for pair in kind.cross for name in pair]:
        if name not in platforms:
            return "{}: toolchains platform {} is not in platforms.json".format(lang, name)
    return ""

def toolchains_error(lang, spec, platforms):
    """Returns why the toolchains block cannot be turned into targets, or an empty string."""
    for block, kind in zip([spec] + spec.get("extra", []), _kinds(lang, spec)):
        error = _kind_error(lang, block, kind, platforms)
        if error:
            return error
    seen = {}
    for row in toolchain_rows(lang, spec, platforms):
        if "{" in row["toolchain"]:
            return "{}: target {} has a placeholder that is not in its os, cpu, names or variants".format(lang, row["toolchain"])
        if row["name"] in seen:
            return "{}: two toolchains are named {}".format(lang, row["name"])
        seen[row["name"]] = True
    return ""

def _cells(kind, platforms):
    if kind.platforms == None:
        return [None]
    cells = []
    for name in kind.platforms:
        cells.append((name, name, None))
        cells.extend([(name, name, libc) for libc in kind.libc if libc in platforms[name]["libc"]])
    if kind.all_pairs:
        cells.extend([(exec, target, None) for exec in kind.platforms for target in kind.platforms if exec != target])
    cells.extend([(pair[0], pair[1], None) for pair in kind.cross])
    return cells

def _combinations(variants):
    combos = [[]]
    for axis, values in sorted(variants.items()):
        combos = [combo + [(axis, name, value)] for combo in combos for name, value in sorted(values.items())]
    return combos

def _fill(template, slug, platform, exec_platform, combo):
    target = template.replace("{platform}", slug)
    for row, prefix in [(platform, ""), (exec_platform, "exec_")]:
        if not row:
            continue
        for key, value in [("os", row["os"]), ("cpu", row["cpu"])] + row.get("names", {}).items():
            target = target.replace("{" + prefix + key + "}", value)
    for axis, name, _ in combo:
        target = target.replace("{" + axis + "}", name)
    return target

def _row(kind, platforms, cell, combo):
    has_exec = kind.side in ["exec", "both"]
    has_target = kind.side in ["target", "both"]
    exec_list = None
    target_list = None
    exec_extra = []
    extra = []
    parts = []
    exec_row = None
    shaped = None
    derived = False
    if cell:
        exec, target, libc = cell
        exec_row = platforms[exec]
        target_row = platforms[target]
        parts = [exec] + (["to", target] if exec != target else []) + ([libc] if libc else [])
        derived = exec != target or libc != None
        shaped = target_row if has_target else exec_row
        if has_exec:
            exec_list = exec_row["constraints"]
            exec_extra = _union(kind.os_constraints.get(exec_row["os"], []))
        if has_target:
            target_list = _union(target_row["constraints"], target_row["libc"][libc]["constraints"] if libc else [])
            extra = _union(kind.os_constraints.get(target_row["os"], []))
    settings = kind.settings
    for _, name, value in combo:
        parts = parts + [name]
        extra = _union(extra, value.get("constraints", []))
        settings = _union(settings, value.get("target_settings", []))
    if has_target:
        if extra:
            target_list = _union(target_list or [], extra)
    else:
        exec_extra = _union(exec_extra, extra)
    if exec_extra:
        exec_list = _union(exec_list or [], exec_extra)
    if not cell:
        name = [kind.bare] + parts
    elif derived:
        name = ([kind.label] if kind.label else []) + parts
    else:
        name = [kind.prefix] + parts
    depth = max(len(exec_list or []), len(target_list or [])) + len(settings) - len(kind.settings)
    rank = str(99 - depth)
    return {
        "exec_compatible_with": exec_list,
        "name": "r{}_{}".format("0" * (2 - len(rank)) + rank, "_".join(name)),
        "target_compatible_with": target_list,
        "target_settings": settings or None,
        "toolchain": _fill(kind.target, "_".join(parts), shaped, exec_row, combo),
        "toolchain_type": kind.type,
    }

def toolchain_rows(lang, spec, platforms):
    """Returns the attributes of each toolchain() of a language, ordered by name, the most constrained first."""
    rows = [
        _row(kind, platforms, cell, combo)
        for kind in _kinds(lang, spec)
        for cell in _cells(kind, platforms)
        for combo in _combinations(kind.variants)
    ]
    return sorted(rows, key = lambda row: row["name"])
