"""Quality taxonomy: every family with its file classes."""

load("//core/modules:langs.bzl", "CORE_FAMILIES", "LANGS")

visibility("private")

CORE_TAXONOMY = {
    family: row["classes"]
    for family, row in CORE_FAMILIES.items()
}

LANG_JSON_FAMILIES = {
    row["quality"].get("family", lang): row["quality"]["classes"]
    for lang, row in LANGS.items()
    if row.get("quality", {}).get("classes")
}

_ROWS = CORE_TAXONOMY | LANG_JSON_FAMILIES

TAXONOMY = {family: _ROWS[family] for family in sorted(_ROWS.keys())}

def taxonomy_schema_error(taxonomy = TAXONOMY):
    """Returns an error string for a malformed taxonomy, else the empty string."""
    seen = {}
    for family in sorted(taxonomy.keys()):
        if not taxonomy[family]:
            return "taxonomy: family '" + family + "' has no classes"
        for class_id in taxonomy[family]:
            if class_id in seen:
                return "taxonomy: class '" + class_id + "' listed under both '" + seen[class_id] + "' and '" + family + "'"
            seen[class_id] = family
    return ""

TAXONOMY_CLASSES = sorted([class_id for classes in TAXONOMY.values() for class_id in classes])

CLASS_TO_FAMILY = {
    class_id: family
    for family, classes in TAXONOMY.items()
    for class_id in classes
}
