"""Writes the Rust source that embeds the patches dx generate gives consumers."""

import argparse
import json
import re
import sys
from collections.abc import Iterable, Iterator, Sequence
from pathlib import Path

_OVERRIDES = ("single_version_override", "archive_override")
_DEP = "bazel_dep"
LABEL = re.compile(r'"(?:@rules_dx)?//patches/([^:"]+):([^"]+\.patch)"')
_RULES_DX_LABEL = re.compile(r'["\']@@?rules_dx\+?//')
_RULES_DX_DEP = re.compile(r'bazel_dep\([^)]*\bname\s*=\s*["\']rules_dx["\']')

Label = tuple[str, str]
PatchedModule = tuple[str, str, int, list[Label], bool, bool]
PlannedModule = tuple[str, str, int, bool, list[Label]]


def _group(pattern: str, body: str) -> str:
    """Return the first group of the pattern's match, which the body must contain."""
    match = re.search(pattern, body)
    if match is None:
        msg = f"{pattern!r} not found in {body!r}"
        raise ValueError(msg)
    return str(match.group(1))


def rules_dx_dependencies(patch_text: str) -> list[str]:
    """Return the added text of each patched file whose module needs rules_dx."""
    files: list[list[str]] = []
    for line in patch_text.splitlines():
        if line.startswith("+++"):
            files.append([])
        elif line.startswith("+") and files:
            files[-1].append(line[1:])
    found: list[str] = []
    for added in files:
        found += [line for line in added if _RULES_DX_LABEL.search(line)]
        found += [match.group(0) for match in _RULES_DX_DEP.finditer("\n".join(added))]
    return found


def _bodies(module_text: str, call: str) -> Iterator[str]:
    """Return the text between the parentheses of each top-level `call` in MODULE."""
    for start in re.finditer(rf"^{call}\(", module_text, re.MULTILINE):
        depth = 1
        quote: str | None = None
        index = start.end()
        while depth:
            char = module_text[index]
            if quote is not None:
                if char == "\\":
                    index += 1
                elif char == quote:
                    quote: str | None = None
            elif char in "\"'":
                quote = char
            elif char == "#":
                index = module_text.index("\n", index)
            elif char == "(":
                depth += 1
            elif char == ")":
                depth -= 1
            index += 1
        yield module_text[start.end() : index - 1]


def patched_modules(module_text: str) -> list[PatchedModule]:
    """Return [(module, version, strip, [(package, file)], cmds, dev_only)]; dev_only is also true without a bazel_dep."""
    deps: dict[str, tuple[str, bool]] = {}
    for body in _bodies(module_text, _DEP):
        name = _group(r'(?<!\w)name = "([^"]+)"', body)
        version = re.search(r'(?<!\w)version = "([^"]+)"', body)
        deps[name] = (
            version.group(1) if version else "",
            "dev_dependency = True" in body,
        )
    found: list[PatchedModule] = []
    for body in (b for call in _OVERRIDES for b in _bodies(module_text, call)):
        name = _group(r'module_name = "([^"]+)"', body)
        labels = LABEL.findall(body)
        if not labels:
            continue
        version = re.search(r'(?<!\w)version = "([^"]+)"', body)
        strip = re.search(r"patch_strip = (\d+)", body)
        found.append(
            (
                name,
                version.group(1) if version else deps.get(name, ("", False))[0],
                int(strip.group(1)) if strip else 0,
                labels,
                "patch_cmds" in body,
                deps.get(name, ("", True))[1],
            )
        )
    return found


def plan(
    module_text: str,
    users: Iterable[str],
    root_only: Iterable[Label] = frozenset(),
    consumer_only: Iterable[tuple[str, str, str]] = (),
) -> list[PlannedModule]:
    """Return [(module, version, strip, dev_only, [(package, file)])] for consumers."""
    modules = patched_modules(module_text)
    applied = {
        (name, file) for name, _, _, labels, _, _ in modules for _, file in labels
    }
    for name, file in sorted(set(root_only) - applied):
        msg = (
            f"patches/users.bzl: ROOT_ONLY_PATCHES lists {name}:{file}, "
            "which MODULE.bazel does not apply"
        )
        raise SystemExit(msg)
    extra: dict[str, list[Label]] = {}
    for name, package, file in consumer_only:
        extra.setdefault(name, []).append((package, file))
    patched = {module[0] for module in modules}
    for name in sorted(set(extra) - patched):
        msg = (
            f"patches/users.bzl: CONSUMER_ONLY_PATCHES lists {name}, "
            "which MODULE.bazel does not patch"
        )
        raise SystemExit(msg)
    for name in sorted(set(users) - patched):
        msg = (
            f"patches/users.bzl: USER_MODULES lists {name}, "
            "which MODULE.bazel does not patch"
        )
        raise SystemExit(msg)
    out: list[PlannedModule] = []
    for name, version, strip, all_labels, cmds, dev_only in modules:
        if name not in users:
            msg = (
                f"patches/users.bzl: MODULE.bazel patches {name}; "
                "list it in USER_MODULES"
            )
            raise SystemExit(msg)
        if cmds:
            msg = (
                f"patches/users.bzl: the {name} override has patch_cmds, "
                "which consumers cannot get"
            )
            raise SystemExit(msg)
        labels = [
            (package, file)
            for package, file in all_labels
            if (name, file) not in root_only
        ] + extra.get(name, [])
        out.append((name, version, strip, dev_only, labels))
    return out


def rust(
    modules: Iterable[PlannedModule],
    copies: str,
    go_version: str,
    go_sdks: Iterable[str],
) -> str:
    """Return the Rust source for the planned modules."""
    rows = []
    for name, version, strip, opt_in, labels in modules:
        patches = ", ".join(
            f"Patch {{ file: {json.dumps(file)}, "
            f"text: include_str!({json.dumps(f'{copies}/{package}/{file}')}) }}"
            for package, file in labels
        )
        rows.append(
            f"Module {{ name: {json.dumps(name)}, "
            f"opt_in: {'true' if opt_in else 'false'}, patch_strip: {strip}, "
            f"patches: &[{patches}], version: {json.dumps(version)} }}"
        )
    sdks = ", ".join(
        "(" + ", ".join(json.dumps(part) for part in sdk.split(",")) + ")"
        for sdk in go_sdks
    )
    return "\n".join(
        [
            "//! Patches the consumer modules get, embedded from the patch files.",
            "",
            "/// Modules that get patches.",
            f"pub const MODULES: &[Module] = &[{', '.join(rows)}];",
            "",
            "/// Go SDK version the patches pin.",
            f"pub const GO_SDK_VERSION: &str = {json.dumps(go_version)};",
            "",
            "/// Go SDK platform, archive and checksum triples.",
            f"pub const GO_SDKS: &[(&str, &str, &str)] = &[{sdks}];",
            "",
            "/// A patch file and its text.",
            "#[derive(Clone, Copy, Debug)]",
            "pub struct Patch {",
            "    /// File name of the patch.",
            "    pub file: &'static str,",
            "    /// Contents of the patch.",
            "    pub text: &'static str,",
            "}",
            "",
            "/// A module and the patches it gets.",
            "#[derive(Clone, Copy, Debug)]",
            "pub struct Module {",
            "    /// Name of the module.",
            "    pub name: &'static str,",
            "    /// Whether the module is patched only when the consumer opts in.",
            "    pub opt_in: bool,",
            "    /// Number of leading path components the patches strip.",
            "    pub patch_strip: u32,",
            "    /// Patches applied to the module.",
            "    pub patches: &'static [Patch],",
            "    /// Version of the module.",
            "    pub version: &'static str,",
            "}",
            "",
        ]
    )


def main(argv: Sequence[str]) -> None:
    """Read MODULE.bazel and writes the Rust source."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--module", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--copies", required=True)
    parser.add_argument("--user", action="append", default=[])
    parser.add_argument("--root-only", action="append", default=[])
    parser.add_argument("--consumer-only", action="append", default=[])
    parser.add_argument("--go-version", required=True)
    parser.add_argument("--go-sdk", action="append", default=[])
    args = parser.parse_args(argv[1:])
    module_text = Path(args.module).read_text(encoding="utf-8")
    root_only = {
        (package, file)
        for package, file in (entry.split(":", 1) for entry in args.root_only)
    }
    consumer_only = [
        (name, package, file)
        for name, package, file in (entry.split(":", 2) for entry in args.consumer_only)
    ]
    modules = plan(module_text, set(args.user), root_only, consumer_only)
    with Path(args.out).open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(rust(modules, args.copies, args.go_version, args.go_sdk))


if __name__ == "__main__":
    main(sys.argv)
