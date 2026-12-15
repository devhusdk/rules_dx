"""Validation of the environment names and values."""

_HOST_RESERVED_STEMS = (
    "aux",
    "com1",
    "com2",
    "com3",
    "com4",
    "com5",
    "com6",
    "com7",
    "com8",
    "com9",
    "con",
    "lpt1",
    "lpt2",
    "lpt3",
    "lpt4",
    "lpt5",
    "lpt6",
    "lpt7",
    "lpt8",
    "lpt9",
    "nul",
    "prn",
)

_EXECUTABLE_SUFFIXES = (".bat", ".cmd", ".com", ".exe")

_RESERVED_HOST_NAMES = (".rules_dx_managed",)

_WINDOWS_FORBIDDEN_CHARS = ':<>"|?*'

# Bazel Starlark strings hold UTF-8 bytes, one per element, and have no ord().
# C0 controls and DEL are single bytes; a C1 control (U+0080..U+009F) is the
# lead byte \302 followed by one of _C1_TRAIL_BYTES. Together these match
# Rust's char::is_control, which dx_path applies to the paths the env shard
# writer accepts.
_C0_CONTROL_BYTES = "\000\001\002\003\004\005\006\007\010\011\012\013\014\015\016\017\020\021\022\023\024\025\026\027\030\031\032\033\034\035\036\037\177"

_C1_LEAD_BYTE = "\302"

_C1_TRAIL_BYTES = "\200\201\202\203\204\205\206\207\210\211\212\213\214\215\216\217\220\221\222\223\224\225\226\227\230\231\232\233\234\235\236\237"

def env_has_control_char(text):
    """Reports whether text holds a Unicode control character (category Cc)."""
    previous = ""
    for c in text.elems():
        if c in _C0_CONTROL_BYTES:
            return True
        if previous == _C1_LEAD_BYTE and c in _C1_TRAIL_BYTES:
            return True
        previous = c
    return False

def env_name_error(name):
    """Validates one host command name."""
    if name == "":
        return "invalid host name '': must be a non-empty single path component"
    if name == "." or name == "..":
        return "invalid host name '" + name + "': must not be '.' or '..'"
    if "/" in name or "\\" in name:
        return "invalid host name '" + name + "': must not contain '/' or '\\'"
    for c in _WINDOWS_FORBIDDEN_CHARS.elems():
        if c in name:
            return "invalid host name '" + name + "': must not contain '" + c + "', which Windows forbids in file names"
    if env_has_control_char(name):
        return "invalid host name '" + name + "': must not contain a control character"
    lower = name.lower()
    if lower in _RESERVED_HOST_NAMES:
        return "invalid host name '" + name + "': is reserved for the provenance marker"
    for suffix in _EXECUTABLE_SUFFIXES:
        if lower.endswith(suffix):
            return "invalid host name '" + name + "': must not carry an executable suffix (found '" + suffix + "')"
    stem = lower.split(".")[0]
    if stem in _HOST_RESERVED_STEMS:
        return "invalid host name '" + name + "': stem '" + stem + "' is reserved on Windows"
    return ""

def env_tool_error(bin_name, aliases):
    """Validates one tool record, whose host names must be unique without regard to case."""
    primary_error = env_name_error(bin_name)
    if primary_error != "":
        return "invalid bin_name: " + primary_error
    seen = {bin_name.lower(): True}
    for alias in aliases:
        alias_error = env_name_error(alias)
        if alias_error != "":
            return "invalid alias '" + alias + "': " + alias_error
        if alias.lower() in seen:
            return "duplicate host name '" + alias + "'"
        seen[alias.lower()] = True
    return ""

def env_collision_error(records):
    """Detects host-name collisions across tool records."""
    owners_by_key = {}
    for record in records:
        for name in [record.bin_name] + list(record.aliases):
            key = name.lower()
            if key not in owners_by_key:
                owners_by_key[key] = {}
            owners_by_key[key][record.owner] = True
    collisions = []
    for key in sorted(owners_by_key.keys()):
        owners = sorted(owners_by_key[key].keys())
        if len(owners) > 1:
            collisions.append(
                "host name '" + key + "' claimed by " + ", ".join(owners),
            )
    if not collisions:
        return ""
    return "host-name collision: " + "; ".join(collisions)
