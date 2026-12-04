"""Generate docs/languages/<lang>.md from lang.json, defs.bzl and README.md.

A language gets a page once <lang>/lang.json and <lang>/defs.bzl both exist.
Run with --write to regenerate, or without to check.
"""

import json
import os
import posixpath
import re
import sys
import tempfile
from collections.abc import Mapping, Sequence
from pathlib import Path

OUT = "docs/languages"
CONSUMER_TEMPLATE = "tools/testing/consumer/consumer_module.tmpl"
REPO_BLOB = "https://github.com/devhusdk/rules_dx/blob/main/"
UPDATE = "bazel run //tools/docs/languages:languages_bin -- --write"
PLATFORM_NAMES = {
    "linux_arm64": "Linux arm64",
    "linux_x86_64": "Linux x86_64",
    "macos_arm64": "macOS arm64",
    "windows_arm64": "Windows arm64",
    "windows_x86_64": "Windows x86_64",
}
LOAD = re.compile(
    r"^load\(\s*(\"[^\"]+\")\s*,([^\n]*)\)\s*$|^load\(\s*(\"[^\"]+\")\s*,(.*?)\n\)",
    re.MULTILINE | re.DOTALL,
)
LOAD_ITEM = re.compile(r"(?:(\w+)\s*=\s*)?\"(\w+)\"")
ALIAS = re.compile(r"^(\w+)\s*=\s*(\w+)\s*$", re.MULTILINE)
LINK = re.compile(r"\]\(([^)\s#?]+)")
STRING = re.compile(r'"""(.*?)"""|"((?:[^"\\\n]|\\.)*)"', re.DOTALL)
MAX_DESCRIBE_DEPTH = 6
STRING_LITERAL = r"(\"\"\".*?\"\"\"|\"(?:[^\"\\\n]|\\.)*\")"

Attr = tuple[str, str, bool, str]
Info = tuple[str, str, str, list[Attr]]
Load = tuple[str, str]
Row = Mapping[str, str | None]


def manifest_lookup(key: str) -> str | None:
    """Return the runfiles manifest entry for key, or None when there is none."""
    manifest = os.environ.get("RUNFILES_MANIFEST_FILE")
    if manifest is not None and Path(manifest).is_file():
        with Path(manifest).open(encoding="utf-8") as handle:
            for line in handle:
                name, _, value = line.rstrip("\n").partition(" ")
                if name == key:
                    return value
    return None


def runfile(key: str) -> Path:
    """Return the path of the runfile key."""
    found = manifest_lookup(key)
    if found is not None:
        return Path(found)
    return Path(os.environ["TEST_SRCDIR"]) / key


def snapshot_root() -> Path:
    """Write the declared source snapshots into a scratch tree and return its root."""
    root = Path(tempfile.mkdtemp(dir=os.environ.get("TEST_TMPDIR")))
    for variable in ("DX_SOURCES_JSON", "DX_FILES_JSON", "DX_CONSUMER_JSON"):
        files = json.loads(runfile(os.environ[variable]).read_text(encoding="utf-8"))
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
    return root


def languages(root: Path) -> list[str]:
    """Return the names of the languages that have both lang.json and defs.bzl."""
    found = []
    for name in sorted(child.name for child in root.iterdir()):
        base = root / name
        if (base / "lang.json").is_file() and (base / "defs.bzl").is_file():
            found.append(name)
    return found


def rlocation(path: str) -> Path:
    """Return the runfile path for path, exiting when it cannot be found."""
    found = manifest_lookup(path)
    if found is not None:
        return Path(found)
    for base in [os.environ.get("RUNFILES_DIR", ""), sys.argv[0] + ".runfiles"]:
        if base and (Path(base) / path).exists():
            return Path(base) / path
    msg = "languages: cannot find runfile " + path
    raise SystemExit(msg)


def facts() -> dict[str, Row]:
    """Return the support matrix rows keyed by name."""
    local = Path(__file__).absolute().parent.parent / "support_matrix" / "facts.json"
    path = (
        local
        if local.is_file()
        else rlocation("_main/tools/docs/support_matrix/facts.json")
    )
    return {
        row["name"]: row for row in json.loads(path.read_text(encoding="utf-8"))["rows"]
    }


def shard_bzl(root: Path, shard: str) -> str:
    """Return the path of the bzl file under tools/docs that defines shard."""
    pattern = re.compile(
        rf"^({re.escape(shard)}\s*=|def {re.escape(shard)}\()", re.MULTILINE
    )
    base = root / "tools/docs"
    for name in sorted(child.name for child in base.iterdir()):
        for bzl in ("defs.bzl", f"{name}.bzl", "site.bzl"):
            path = f"tools/docs/{name}/{bzl}"
            text = read(root, path)
            if text is not None and pattern.search(text):
                return path
    msg = f"languages: no bzl defines {shard}"
    raise SystemExit(msg)


CORE_DEFS = "core/defs.bzl"


def core_exports(root: Path, name: str) -> bool:
    """Return True when core/defs.bzl, the file for non-language rules, has name."""
    text = read(root, CORE_DEFS) or ""
    return (
        re.search(rf"^{re.escape(name)} = _{re.escape(name)}$", text, re.MULTILINE)
        is not None
    )


def shard_owner(root: Path, shard: str) -> str | None:
    """Return the first language whose lang.json lists shard as an entry point."""
    for lang in languages(root):
        if shard in json.loads(read(root, f"{lang}/lang.json") or "")["entry_points"]:
            return lang
    return None


def defines(text: str | None, name: str) -> bool:
    """Return True when the Starlark text defines or assigns name at top level."""
    pattern = rf"^({re.escape(name)}\s*=|def {re.escape(name)}\()"
    return re.search(pattern, text or "", re.MULTILINE) is not None


def entry_bzl(root: Path, lang: str, name: str) -> str:
    """Return the top-level <lang>/*.bzl that defines name, preferring defs.bzl."""
    defs = f"{lang}/defs.bzl"
    if defines(read(root, defs), name):
        return defs
    for bzl in sorted(child.name for child in (root / lang).iterdir()):
        path = f"{lang}/{bzl}"
        if bzl.endswith(".bzl") and defines(read(root, path), name):
            return path
    return defs


def read(root: Path, path: str) -> str | None:
    """Return the text of root/path, or None when it cannot be read."""
    try:
        return (root / path).read_text(encoding="utf-8")
    except OSError:
        return None


def consumer_module(root: Path, consumer: str) -> str | None:
    """Return the consumer MODULE.bazel text, the default one when a fixture has none."""
    module = read(root, f"{consumer}/consumer.MODULE.bazel")
    if module is not None:
        return module
    template = read(root, CONSUMER_TEMPLATE)
    if template is None or read(root, f"{consumer}/BUILD.bazel") is None:
        return None
    return template.replace("{version}", "<release>")


def label_path(label: str, current: str) -> str | None:
    """Resolve a Starlark label relative to file current, or None for other repos."""
    if label.startswith("//"):
        package, _, target = label[2:].partition(":")
        return (package + "/" + target).lstrip("/")
    if label.startswith(":"):
        return (
            posixpath.dirname(current) + "/" + label[1:]
            if posixpath.dirname(current)
            else label[1:]
        )
    return None


def loads(text: str) -> dict[str, Load]:
    """Return the load table of a Starlark file: local name to (label, remote name)."""
    table: dict[str, Load] = {}
    for match in LOAD.finditer(text):
        label = (match.group(1) or match.group(3)).strip('"')
        body = match.group(2) if match.group(1) else match.group(4)
        for local, remote in LOAD_ITEM.findall(body):
            table[local or remote] = (label, remote)
    return table


def balanced(text: str, start: int, opener: str, closer: str) -> int:
    """Return the index just past the bracket that closes the one at start."""
    depth = 0
    index = start
    while index < len(text):
        char = text[index]
        if char in "\"'":
            quote = '"""' if text.startswith('"""', index) else char
            index = text.find(quote, index + len(quote))
            while index != -1 and text[index - 1] == "\\" and quote != '"""':
                index = text.find(quote, index + 1)
            if index == -1:
                return len(text)
            index += len(quote)
            continue
        if char == "#":
            index = text.find("\n", index)
            if index == -1:
                return len(text)
            continue
        if char == opener:
            depth += 1
        elif char == closer:
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    return len(text)


def unquote(raw: str | None) -> str:
    """Decode a Starlark string literal body and collapse its whitespace."""
    return (
        re.sub(r"\s+", " ", bytes(raw, "utf-8").decode("unicode_escape").strip())
        if raw is not None and raw != ""
        else ""
    )


def parts(match: re.Match[str]) -> str:
    """Return the body of a matched Starlark string literal."""
    return str(match.group(1) if match.group(1) is not None else match.group(2))


def dedent(text: str) -> str:
    """Dedent a docstring body relative to its continuation lines."""
    lines = text.strip("\n").splitlines()
    margin = min(
        (len(line) - len(line.lstrip()) for line in lines[1:] if line.strip()),
        default=0,
    )
    return (
        "\n".join(
            [lines[0].strip()] + [line[margin:].rstrip() for line in lines[1:]]
        ).strip()
        if lines
        else ""
    )


def attrs_of(call: str) -> list[Attr]:
    """Return the (name, type, mandatory, doc) of each attr declared in a rule call."""
    start = call.find("attrs")
    if start == -1:
        return []
    brace = call.find("{", start)
    if brace == -1:
        return []
    block = call[brace : balanced(call, brace, "{", "}")]
    found: list[Attr] = []
    for item in re.finditer(
        r"^\s{1,12}\"(\w+)\":\s*attr\.(\w+)\(", block, re.MULTILINE
    ):
        end = balanced(block, item.end() - 1, "(", ")")
        body = block[item.end() : end]
        doc = re.search(rf"\bdoc\s*=\s*{STRING_LITERAL}", body, re.DOTALL)
        text = ""
        if doc:
            text = unquote(parts(_string(doc.group(1))))
        mandatory = re.search(r"mandatory\s*=\s*True", body) is not None
        found.append((item.group(1), item.group(2), mandatory, text))
    return found


def _string(literal: str) -> re.Match[str]:
    """Match a Starlark string literal that a regex has already isolated."""
    match = STRING.match(literal)
    if match is None:
        msg = f"languages: not a string literal: {literal}"
        raise SystemExit(msg)
    return match


def describe_macro(text: str, name: str) -> Info | None:
    """Describe the `def name(...)` macro in text, or return None when there is none."""
    func = re.search(rf"^def {re.escape(name)}\(", text, re.MULTILINE)
    if not func:
        return None
    end = balanced(text, func.end() - 1, "(", ")")
    signature = re.sub(r"\s+", " ", text[func.end() : end - 1]).strip().rstrip(",")
    signature = re.sub(r"\(\s+", "(", signature)
    after = re.match(rf"\s*:\s*\n\s*{STRING_LITERAL}", text[end:], re.DOTALL)
    doc = dedent(parts(_string(after.group(1)))) if after else ""
    return ("macro", signature, doc, [])


def describe_rule(text: str, name: str) -> Info | None:
    """Describe a `name = rule(...)` style assignment in text, or return None."""
    assign = re.search(rf"^{re.escape(name)}\s*=\s*(\w+)\(", text, re.MULTILINE)
    if not assign or assign.group(1) not in (
        "rule",
        "macro",
        "repository_rule",
        "module_extension",
    ):
        return None
    end = balanced(text, assign.end() - 1, "(", ")")
    call = text[assign.end() - 1 : end]
    doc_match = re.search(
        rf"^\s{{4}}doc\s*=\s*{STRING_LITERAL}", call, re.DOTALL | re.MULTILINE
    )
    doc = dedent(parts(_string(doc_match.group(1)))) if doc_match else ""
    return (str(assign.group(1)), "", doc, attrs_of(call))


def describe_factory(text: str, name: str) -> Info | None:
    """Describe a `name = named_source_library(...)` call in text, or return None."""
    factory = re.search(
        rf"^{re.escape(name)}\s*=\s*named_source_library\(", text, re.MULTILINE
    )
    if not factory:
        return None
    end = balanced(text, factory.end() - 1, "(", ")")
    call = text[factory.end() - 1 : end]
    class_id = re.match(r"\(\s*\"([^\"]*)\"", call)
    strings = {}
    for key in ("doc", "srcs_doc"):
        found = re.search(rf"\b{key}\s*=\s*{STRING_LITERAL}", call, re.DOTALL)
        strings[key] = unquote(parts(_string(found.group(1)))) if found else ""
    if not class_id:
        return None
    libs = f"Other {class_id.group(1)} libraries this package depends on."
    attrs: list[Attr] = [
        ("srcs", "label_list", False, strings["srcs_doc"]),
        ("deps", "label_list", False, libs),
    ]
    return ("rule", "", strings["doc"], attrs)


def describe(root: Path, path: str, name: str, depth: int = 0) -> Info | None:
    """Return (kind, signature, doc, attrs) for the definition behind name, or None.

    A load from another repository returns ("reexport", label, upstream name, []).
    """
    if depth > MAX_DESCRIBE_DEPTH:
        return None
    text = read(root, path)
    if text is None:
        return None
    found = (
        describe_macro(text, name)
        or describe_rule(text, name)
        or describe_factory(text, name)
    )
    if found is not None:
        return found
    return describe_indirect(root, path, text, name, depth)


def describe_indirect(
    root: Path, path: str, text: str, name: str, depth: int
) -> Info | None:
    """Describe name when text only aliases or loads it from elsewhere."""
    imported = loads(text)
    alias = re.search(rf"^{re.escape(name)}\s*=\s*(\w+)\s*$", text, re.MULTILINE)
    if alias and alias.group(1) != name:
        target = alias.group(1)
        if target in imported:
            return imported_describe(root, path, imported[target], depth)
        return describe(root, path, target, depth + 1)
    if name in imported:
        return imported_describe(root, path, imported[name], depth)
    return None


def imported_describe(root: Path, path: str, load: Load, depth: int) -> Info | None:
    """Describe a name that path loads from another file or repository."""
    label, remote = load
    if label.startswith("@"):
        return ("reexport", label, remote, [])
    target_path = label_path(label, path)
    if target_path is not None and target_path != "":
        return describe(root, target_path, remote, depth + 1)
    return None


def bullets(items: Sequence[str], fmt: str = "`%s`") -> str:
    """Render items as a Markdown bullet list, or "None." when empty."""
    return "\n".join("- " + fmt % item for item in items) + "\n" if items else "None.\n"


def render(name: str, info: Info | None) -> list[str]:
    """Render the Markdown blocks documenting the definition info of name."""
    out: list[str] = []
    if info is None:
        out.append("No documentation.\n")
        return out
    kind, signature, doc, attrs = info
    if kind == "reexport":
        out.append(
            f"Re-exported from `{signature}`.\n"
            if doc == name
            else f"Re-exported as `{doc}` from `{signature}`.\n"
        )
        return out
    if signature:
        out.append(f"```python\n{name}({signature})\n```\n")
    if doc:
        out.append(doc + "\n")
    if attrs:
        out.append(
            "| Attribute | Type | Required | Description |\n| --- | --- | --- | --- |"
        )
        for attr_name, attr_type, mandatory, text in attrs:
            out.append(
                "| `{}` | `{}` | {} | {} |".format(
                    attr_name,
                    attr_type,
                    "yes" if mandatory else "no",
                    text.replace("|", "\\|"),
                )
            )
        out.append("")
    if not (signature or doc or attrs):
        out.append("No documentation.\n")
    return out


def rebase_links(text: str, lang: str) -> str:
    """Rewrite the relative links of <lang>/README.md text to resolve from OUT.

    Links to Markdown files and to paths under docs/ stay relative; links to any
    other repository path become GitHub blob URLs.
    """

    def rebase(match: re.Match[str]) -> str:
        target = match.group(1)
        if "://" in target or target.startswith(("mailto:", "/")):
            return match.group(0)
        path = posixpath.normpath(posixpath.join(lang, target))
        if not path.startswith("docs/") and not path.endswith(".md"):
            return "](" + REPO_BLOB + path
        return "](" + posixpath.relpath(path, OUT)

    out = []
    fenced = False
    for line in text.splitlines():
        if line.lstrip().startswith("```"):
            fenced = not fenced
        out.append(line if fenced else LINK.sub(rebase, line))
    return "\n".join(out)


def readme_sections(root: Path, lang: str) -> dict[str, str]:
    """Return the `##` sections of <lang>/README.md as an ordered {heading: body}."""
    text = read(root, f"{lang}/README.md")
    sections: dict[str, list[str]] = {}
    if text is None:
        return {}
    heading = None
    fenced = False
    for line in text.splitlines():
        if line.startswith("```"):
            fenced = not fenced
        if not fenced and line.startswith("## "):
            heading = line[3:].strip()
            sections[heading] = []
        elif heading is not None:
            sections[heading].append(line)
    return {
        h: rebase_links("\n".join(b).strip("\n"), lang) for h, b in sections.items()
    }


def with_readme(out: list[str], extra: dict[str, str], heading: str) -> list[str]:
    """Append and consume the README section heading, if there is one."""
    body = extra.pop(heading, "")
    if body:
        out.append(body + "\n")
    return out


def api_docs(
    root: Path,
    lang: str,
    rows: Mapping[str, Row],
    extra: dict[str, str],
) -> list[str]:
    """Return the API docs section of a language page."""
    row = rows.get(lang)
    if row is None or row.get("doc_shard") is None:
        return []
    out = ["## API docs\n"]
    shard = row["doc_shard"]
    if shard is None or shard == "":
        out.append("There is no API doc tool for this language yet.\n")
        return with_readme(out, extra, "API docs")
    owner = shard_owner(root, shard)
    source = (
        entry_bzl(root, owner, shard) if owner is not None else shard_bzl(root, shard)
    )
    path = source if owner is not None or not core_exports(root, shard) else CORE_DEFS
    out.append(
        (
            "`tools/dx docs` builds the API docs with `{}`; "
            "see [docs](../cli/commands/docs.md).\n"
        ).format(row["doc"])
    )
    out.append("To declare a docs target yourself, load the rule behind it:\n")
    out.append(
        '```python\nload("@rules_dx//{}", "{}")\n```\n'.format(
            "{}:{}".format(*os.path.split(path)), shard
        )
    )
    if owner != lang:
        out.append(f"### `{shard}`\n")
        out.extend(render(shard, describe(root, source, shard)))
    return with_readme(out, extra, "API docs")


def without_markers(text: str) -> str:
    """Drop the `# dx:` ownership comments that dx writes into files it creates."""
    lines = [line for line in text.splitlines() if not line.startswith("# dx:")]
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip("\n")


def quick_start(root: Path, lang: str, title: str) -> list[str]:
    """Return the setup steps, using the consumer fixture that CI builds as example."""
    out = ["## Quick start\n"]
    consumer = f"{lang}/tests/consumer"
    out.append(
        "`MODULE.bazel` sits at the root of your repository and lists the Bazel"
        " modules, meaning external dependencies, that your project uses."
        " Add `rules_dx` to it:\n"
    )
    out.append('```python\nbazel_dep(name = "rules_dx", version = "<release>")\n```\n')
    out.append(
        "Then let dx set up the rest, as in the"
        " [Quickstart](../../README.md#quickstart):\n"
    )
    out.append("```sh\nbazel run @rules_dx//dx/launch:dx -- init --apply\n```\n")
    module = consumer_module(root, consumer)
    if module is not None:
        module = re.sub(
            r'bazel_dep\(name = "rules_dx", version = "[^"]*"\)',
            'bazel_dep(name = "rules_dx", version = "<release>")',
            module,
        )
        out.append(f"For a {title} project, `MODULE.bazel` then looks like this:\n")
        out.append(f"```python\n{without_markers(module)}\n```\n")
    build = read(root, f"{consumer}/BUILD.bazel")
    if build is not None:
        out.append(
            "A `BUILD.bazel` file declares targets: the libraries, binaries and tests"
            " that Bazel builds."
            f" This one is a small {title} package from [`{consumer}`]"
            f"({REPO_BLOB}{consumer}/BUILD.bazel):\n"
        )
        out.append(f"```python\n{without_markers(build)}\n```\n")
    out.append(
        "Build and test everything. `//...` means every target in the repository:\n"
    )
    out.append("```sh\ntools/dx test //...\n```\n")
    return out


def table(rows: Sequence[tuple[str, Sequence[str], str]]) -> str:
    """Render label/items/format rows as a two column Markdown table."""
    out = ["| | |", "| --- | --- |"]
    for label, items, fmt in rows:
        out.append(
            "| {} | {} |".format(
                label, ", ".join(fmt % item for item in items) if items else "none"
            )
        )
    return "\n".join(out) + "\n"


def page(root: Path, lang: str, rows: Mapping[str, Row]) -> str:
    """Return the generated Markdown page of a language."""
    meta = json.loads(read(root, f"{lang}/lang.json") or "")
    defs = f"{lang}/defs.bzl"
    title = meta["title"]
    names = meta["entry_points"]
    out = [
        f"# {title}\n",
        (
            f"<!-- Generated by {UPDATE} from {lang}/lang.json and {defs}."
            " Do not edit. -->\n"
        ),
    ]
    out.append(
        f"This page helps you build, test and check {title} code with rules_dx.\n"
    )
    out.extend(quick_start(root, lang, title))
    extra = readme_sections(root, lang)
    platforms = extra.pop("Platforms", "")
    api = api_docs(root, lang, rows, extra)
    for heading, body in extra.items():
        out.append(f"## {heading}\n")
        if body:
            out.append(body + "\n")
    out.append("## Rules\n")
    files = {name: entry_bzl(root, lang, name) for name in names}
    if names:
        shown = ", ".join(f'"{n}"' for n in [n for n in names if files[n] == defs][:3])
        out.append(
            "`load` brings rules into a `BUILD.bazel` file."
            f" Load the ones you use from `@rules_dx//{lang}:defs.bzl`:\n"
        )
        out.append(f'```python\nload("@rules_dx//{lang}:defs.bzl", {shown})\n```\n')
    else:
        out.append("None.\n")
    for name in names:
        out.append(f"### `{name}`\n")
        if files[name] != defs:
            out.append(
                "Load it from `@rules_dx//{}:{}`.\n".format(*os.path.split(files[name]))
            )
        out.extend(render(name, describe(root, files[name], name)))
    out.append("## Tools and package files\n")
    out.append(f"dx runs these tools and reads these package files for {title}:\n")
    out.append(
        table(
            [
                ("Tools", meta["tools"], "`%s`"),
                ("Ecosystems", meta["ecosystems"], "%s"),
                ("Manifests", meta["manifests"], "`%s`"),
                ("Lockfiles", meta["lockfiles"], "`%s`"),
            ]
        )
    )
    out.append("## Platforms\n")
    out.append(f"{title} builds and tests on:\n")
    out.append(bullets([PLATFORM_NAMES.get(p, p) for p in meta["platforms"]], "%s"))
    if platforms:
        out.append(platforms + "\n")
    out.extend(api)
    return "\n".join(out).rstrip("\n") + "\n"


def pages(root: Path) -> dict[str, str]:
    """Return the generated pages keyed by repository path."""
    rows = facts()
    return {f"{OUT}/{lang}.md": page(root, lang, rows) for lang in languages(root)}


def find_root() -> Path:
    """Return the workspace root to read from."""
    if "BUILD_WORKSPACE_DIRECTORY" in os.environ:
        return Path(os.environ["BUILD_WORKSPACE_DIRECTORY"])
    if "DX_SOURCES_JSON" in os.environ:
        return snapshot_root()
    return Path.cwd()


def main() -> int:
    """Check or regenerate the language pages and return the exit code."""
    root = find_root()
    want = pages(root)
    existing = set()
    directory = root / OUT
    if directory.is_dir():
        existing = {
            f"{OUT}/{child.name}"
            for child in directory.iterdir()
            if child.name.endswith(".md")
        }
    if "--write" in sys.argv:
        directory.mkdir(parents=True, exist_ok=True)
        for path in existing - set(want):
            (root / path).unlink()
        for path, text in want.items():
            (root / path).write_text(text, encoding="utf-8", newline="\n")
        return 0
    stale = sorted(p for p, t in want.items() if read(root, p) != t) + sorted(
        existing - set(want)
    )
    if stale:
        sys.stderr.write(f"out of date: {', '.join(stale)}; run: {UPDATE}\n")
        return 1
    sys.stdout.write("Language pages match lang.json and defs.bzl\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
