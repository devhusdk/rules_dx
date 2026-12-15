"""Shared normalized shard pipeline."""

visibility(["//core/..."])

_PLAN_SHARD_ASCII_LETTERS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"

# Bazel Starlark strings hold UTF-8 bytes, one per element, and have no ord().
# C0 controls and DEL are single bytes; a C1 control (U+0080..U+009F) is the
# lead byte \302 followed by one of _PLAN_SHARD_C1_TRAIL_BYTES. Together these match
# Rust's char::is_control, which dx_path applies to the paths the env and
# codegen shard writers accept.
_PLAN_SHARD_C0_CONTROL_BYTES = "\000\001\002\003\004\005\006\007\010\011\012\013\014\015\016\017\020\021\022\023\024\025\026\027\030\031\032\033\034\035\036\037\177"

_PLAN_SHARD_C1_LEAD_BYTE = "\302"

_PLAN_SHARD_C1_TRAIL_BYTES = "\200\201\202\203\204\205\206\207\210\211\212\213\214\215\216\217\220\221\222\223\224\225\226\227\230\231\232\233\234\235\236\237"

def plan_shard_has_control_char(text):
    """Reports whether text holds a Unicode control character (category Cc)."""
    previous = ""
    for c in text.elems():
        if c in _PLAN_SHARD_C0_CONTROL_BYTES:
            return True
        if previous == _PLAN_SHARD_C1_LEAD_BYTE and c in _PLAN_SHARD_C1_TRAIL_BYTES:
            return True
        previous = c
    return False

def plan_shard_path_is_absolute(path):
    """Reports whether a path is absolute or carries a Windows drive prefix."""
    if path.startswith("/"):
        return True
    return len(path) >= 2 and path[0] in _PLAN_SHARD_ASCII_LETTERS and path[1] == ":"

def plan_shard_exec_matches(file_path, exec_path):
    """Reports whether a Bazel file path satisfies an exec-path suffix."""
    return file_path == exec_path or file_path.endswith("/" + exec_path)

def plan_shard_emit(ctx, kind, producer, group_flag, group, specs, suffix, mnemonic):
    """Runs the shard writer over raw entry specs and returns the shard File."""
    out = ctx.actions.declare_file(ctx.label.name + suffix)
    args = ctx.actions.args()
    args.add("--producer", producer)
    args.add(group_flag, group)
    for spec in specs:
        args.add("--entry", spec)
    args.add("--output", out.path)
    ctx.actions.run(
        executable = ctx.executable._writer,
        arguments = [args],
        outputs = [out],
        mnemonic = mnemonic,
        progress_message = "Dx " + kind + " shard %{label}",
    )
    return out

def plan_shard_edge_targets(rule_attr, name):
    """Returns the targets behind one dependency-like rule attribute."""
    value = getattr(rule_attr, name, [])
    if value == None:
        return []
    if type(value) == "Target":
        return [value]
    return value

def plan_shard_producer_error(producer, kind):
    """Validates one contributor label in observation rendering."""
    if producer == "":
        return "invalid " + kind + " record: producer must be a non-empty label"
    if not (producer.startswith("//") or producer.startswith("@")):
        return "invalid " + kind + " record '" + producer + "': producer must be a label in observation rendering"
    return ""

def plan_shard_record_error(producer, kind, second_error, entries, entry_error_of, claim_key_of, duplicate_kind):
    """Validates one contributor record with schema callbacks."""
    error = plan_shard_producer_error(producer, kind)
    if error != "":
        return error
    if second_error != "":
        return "invalid " + kind + " record '" + producer + "': " + second_error
    if len(entries) == 0:
        return "invalid " + kind + " record '" + producer + "': entries must be non-empty (targets with no contribution carry no record)"
    seen = {}
    for entry in entries:
        error = entry_error_of(entry)
        if error != "":
            return "invalid " + kind + " record '" + producer + "': " + error
        claim = claim_key_of(entry)
        if claim in seen:
            return "invalid " + kind + " record '" + producer + "': duplicate " + duplicate_kind + " '" + claim + "'"
        seen[claim] = True
    return ""

def plan_shard_merge_records(records, owner_of, entry_key_of, make_record):
    """Merges records into deterministic normalized order."""
    entries_by_owner = {}
    for record in records:
        owner = owner_of(record)
        owned = entries_by_owner.setdefault(owner, {})
        for entry in record.entries:
            owned[entry_key_of(entry)] = entry
    merged = []
    for owner in sorted(entries_by_owner.keys()):
        entries = [
            entries_by_owner[owner][key]
            for key in sorted(entries_by_owner[owner].keys())
        ]
        merged.append(make_record(owner[0], owner[1], entries))
    return merged

def plan_shard_conflict_error(records, owner_of, entry_key_of, claim_key_of, conflict_prefix, claim_kind):
    """Detects incompatible claims across records with schema callbacks."""
    claimants_by_key = {}
    for record in records:
        owner = owner_of(record)
        for entry in record.entries:
            claim = owner + entry_key_of(entry)
            grouped = claimants_by_key.setdefault(claim_key_of(entry), {})
            grouped[claim] = True
    conflicts = []
    for key in sorted(claimants_by_key.keys()):
        claims = sorted(claimants_by_key[key].keys())
        if len(claims) > 1:
            conflicts.append(
                claim_kind + " '" + key + "' claimed by " +
                ", ".join([claim[0] for claim in claims]),
            )
    if not conflicts:
        return ""
    return conflict_prefix + ": " + "; ".join(conflicts)

def plan_shard_fingerprint(merged, encode_record):
    """Renders the normalized complete-plan hash input from already merged records."""
    return json.encode([encode_record(record) for record in merged])

def plan_shard_aspect_inputs(target, ctx, direct_info, collected_info, output_group, attr_names):
    """Collects direct plus transitive records and files for an aspect as depsets, never flattened."""
    direct_records = []
    if direct_info in target:
        direct_records = target[direct_info].direct
    transitive_records = []
    transitive_files = []
    if OutputGroupInfo in target:
        groups = target[OutputGroupInfo]
        if output_group in groups:
            transitive_files.append(groups[output_group])
    for name in attr_names:
        for dep in plan_shard_edge_targets(ctx.rule.attr, name):
            if collected_info in dep:
                transitive_records.append(dep[collected_info].records)
            if OutputGroupInfo in dep:
                groups = dep[OutputGroupInfo]
                if output_group in groups:
                    transitive_files.append(groups[output_group])
    merged_records = depset(direct_records, transitive = transitive_records)
    return struct(
        merged_records = merged_records,
        transitive_files = transitive_files,
    )

def plan_shard_subject_records(target, direct_info, collected_info):
    """Returns the collected records for a subject, falling back to direct."""
    if collected_info in target:
        return target[collected_info].records.to_list()
    elif direct_info in target:
        return target[direct_info].transitive.to_list()
    return []

def plan_shard_subject_files(target, output_group):
    """Returns the output-group files for a subject sorted by basename."""
    if OutputGroupInfo in target:
        groups = target[OutputGroupInfo]
        if output_group in groups:
            return sorted(
                groups[output_group].to_list(),
                key = lambda f: f.basename,
            )
    return []
