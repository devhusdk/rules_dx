"""Renders patches/README.md with the Version column taken from MODULE.bazel."""

import re
import sys

_OVERRIDE = re.compile(r"\n[a-z_]+_override\((.*?)\n\)", re.S)
_DEP = re.compile(r'bazel_dep\(name = "([^"]+)", version = "([^"]+)"')
_PATCH = re.compile(r'"//patches/[^:"]+:([^"]+\.patch)"')
_LABEL = re.compile(r'"(?:@rules_dx)?//patches/([^:"]+):([^"]+\.patch)"')


def overrides(module_text):
    """Returns {module: (version, [patch names])} for each override."""
    found = {}
    deps = dict(_DEP.findall(module_text))
    for body in _OVERRIDE.findall(module_text):
        name = re.search(r'module_name = "([^"]+)"', body)
        version = re.search(r'version = "([^"]+)"', body)
        if not name:
            continue
        pinned = version.group(1) if version else deps.get(name.group(1))
        if not pinned:
            continue
        found[name.group(1)] = (pinned, _PATCH.findall(body))
    return found


def render(module_text, readme_text, root_only=()):
    """Returns the README with each table row's Version set from MODULE.bazel."""
    known = overrides(module_text)
    deps = dict(_DEP.findall(module_text))
    listed = {}
    out = []
    for line in readme_text.split("\n"):
        cells = line.split(" | ", 3)
        if (
            len(cells) == 4
            and cells[0].startswith("| `")
            and not cells[0].startswith("| `---")
        ):
            module = cells[0][3:].split("`", 1)[0]
            if module not in known and cells[2].strip() == "none" and module in deps:
                known[module] = (deps[module], [])
            if module not in known:
                raise SystemExit(
                    "patches/README.md: %s has no override in MODULE.bazel" % module
                )
            version, patches = known[module]
            row = re.findall(r"`([^`]+\.patch)`", cells[2])
            kept = module in root_only or any(
                "%s/%s" % (module, patch) in root_only for patch in row
            )
            if row and kept != cells[3].startswith("Root only."):
                raise SystemExit(
                    "patches/README.md: a %s row starts with `Root only.` exactly when patches/users.bzl keeps its patch from consumers"
                    % module
                )
            for patch in row:
                if patch not in patches:
                    raise SystemExit(
                        "patches/README.md: %s lists %s, which MODULE.bazel does not apply"
                        % (module, patch)
                    )
            listed.setdefault(module, set()).update(row)
            cells[1] = version
            line = " | ".join(cells)
        out.append(line)
    for module, (_, patches) in known.items():
        for patch in patches:
            if patch not in listed.get(module, ()):
                raise SystemExit(
                    "patches/README.md: %s does not list %s, which MODULE.bazel applies"
                    % (module, patch)
                )
    sections = {}
    for block in readme_text.split("\n## ")[1:]:
        heading, _, body = block.partition("\n")
        for name in re.findall(r"[\w-]+", heading):
            sections[name] = sections.get(name, "") + body
    tabled = set()
    for body in _OVERRIDE.findall(module_text):
        name = re.search(r'module_name = "([^"]+)"', body)
        if name and name.group(1) in known:
            tabled.update(_LABEL.findall(body))
    for directory, patch in sorted(set(_LABEL.findall(module_text))):
        if (directory, patch) in tabled:
            continue
        if "`%s`" % patch not in sections.get(directory, ""):
            raise SystemExit(
                "patches/README.md: no section for %s names %s, which MODULE.bazel applies"
                % (directory, patch)
            )
    return "\n".join(out)


def main(argv):
    with open(argv[1], encoding="utf-8") as handle:
        module_text = handle.read()
    with open(argv[2], encoding="utf-8") as handle:
        readme_text = handle.read()
    # Bytes, not text: on Windows a text stdout writes CRLF and the host code
    # page, and README.md is checked out as UTF-8 with LF (.gitattributes).
    sys.stdout.buffer.write(
        render(module_text, readme_text, set(argv[3:])).encode("utf-8")
    )


if __name__ == "__main__":
    main(sys.argv)
