"""Writes the Rust source that embeds the patches dx generate gives consumers."""

import argparse
import json
import re
import sys

_OVERRIDE = "single_version_override"
_DEP = "bazel_dep"
_LABEL = re.compile(r'"(?:@rules_dx)?//patches/([^:"]+):([^"]+\.patch)"')
_RULES_DX_LABEL = re.compile(r'["\']@@?rules_dx\+?//')
_RULES_DX_DEP = re.compile(r'bazel_dep\([^)]*\bname\s*=\s*["\']rules_dx["\']')


def rules_dx_dependencies(patch_text):
    """Returns the added text of each patched file that needs the patched module to depend on rules_dx."""
    files = []
    for line in patch_text.splitlines():
        if line.startswith("+++"):
            files.append([])
        elif line.startswith("+") and files:
            files[-1].append(line[1:])
    found = []
    for added in files:
        found += [line for line in added if _RULES_DX_LABEL.search(line)]
        found += [match.group(0) for match in _RULES_DX_DEP.finditer("\n".join(added))]
    return found


def _bodies(module_text, call):
    """Returns the text between the parentheses of each top-level `call` in MODULE.bazel."""
    for start in re.finditer(r"^%s\(" % call, module_text, re.M):
        depth = 1
        quote = None
        index = start.end()
        while depth:
            char = module_text[index]
            if quote:
                if char == "\\":
                    index += 1
                elif char == quote:
                    quote = None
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


def patched_modules(module_text):
    """Returns [(module, version, patch_strip, [(package, file)], has_patch_cmds, dev_only)] in MODULE.bazel order."""
    deps = {}
    for body in _bodies(module_text, _DEP):
        name = re.search(r'(?<!\w)name = "([^"]+)"', body).group(1)
        version = re.search(r'(?<!\w)version = "([^"]+)"', body)
        deps[name] = (version.group(1) if version else "", "dev_dependency = True" in body)
    found = []
    for body in _bodies(module_text, _OVERRIDE):
        name = re.search(r'module_name = "([^"]+)"', body).group(1)
        labels = _LABEL.findall(body)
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
                deps.get(name, ("", False))[1],
            )
        )
    return found


def plan(module_text, users, root_only=frozenset()):
    """Returns [(module, version, patch_strip, dev_only, [(package, file)])] for consumers, or exits on a gap or a stale entry."""
    modules = patched_modules(module_text)
    applied = {(name, file) for name, _, _, labels, _, _ in modules for _, file in labels}
    for name, file in sorted(set(root_only) - applied):
        raise SystemExit(
            "patches/users.bzl: ROOT_ONLY_PATCHES lists %s:%s, which MODULE.bazel does not apply"
            % (name, file)
        )
    patched = {module[0] for module in modules}
    for name in sorted(set(users) - patched):
        raise SystemExit(
            "patches/users.bzl: USER_MODULES lists %s, which MODULE.bazel does not patch"
            % name
        )
    out = []
    for name, version, strip, labels, cmds, dev_only in modules:
        if name not in users:
            raise SystemExit(
                "patches/users.bzl: MODULE.bazel patches %s; list it in USER_MODULES" % name
            )
        if cmds:
            raise SystemExit(
                "patches/users.bzl: the %s override has patch_cmds, which consumers cannot get"
                % name
            )
        labels = [(package, file) for package, file in labels if (name, file) not in root_only]
        out.append((name, version, strip, dev_only, labels))
    return out


def rust(modules, copies, go_version, go_sdks):
    """Returns the Rust source for the planned modules."""
    rows = []
    for name, version, strip, opt_in, labels in modules:
        patches = ", ".join(
            "Patch { file: %s, text: include_str!(%s) }"
            % (json.dumps(file), json.dumps("%s/%s/%s" % (copies, package, file)))
            for package, file in labels
        )
        rows.append(
            "Module { name: %s, version: %s, patch_strip: %d, opt_in: %s, patches: &[%s] }"
            % (json.dumps(name), json.dumps(version), strip, "true" if opt_in else "false", patches)
        )
    sdks = ", ".join(
        "(%s, %s, %s)" % tuple(json.dumps(part) for part in sdk.split(",")) for sdk in go_sdks
    )
    return "\n".join(
        [
            "pub struct Patch {",
            "    pub file: &'static str,",
            "    pub text: &'static str,",
            "}",
            "",
            "pub struct Module {",
            "    pub name: &'static str,",
            "    pub version: &'static str,",
            "    pub patch_strip: u32,",
            "    pub opt_in: bool,",
            "    pub patches: &'static [Patch],",
            "}",
            "",
            "pub const MODULES: &[Module] = &[%s];" % ", ".join(rows),
            "",
            "pub const GO_SDK_VERSION: &str = %s;" % json.dumps(go_version),
            "",
            "pub const GO_SDKS: &[(&str, &str, &str)] = &[%s];" % sdks,
            "",
        ]
    )


def main(argv):
    """Reads MODULE.bazel and writes the Rust source."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--module", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--copies", required=True)
    parser.add_argument("--user", action="append", default=[])
    parser.add_argument("--root-only", action="append", default=[])
    parser.add_argument("--go-version", required=True)
    parser.add_argument("--go-sdk", action="append", default=[])
    args = parser.parse_args(argv[1:])
    with open(args.module, encoding="utf-8") as handle:
        module_text = handle.read()
    root_only = {tuple(entry.split(":", 1)) for entry in args.root_only}
    modules = plan(module_text, set(args.user), root_only)
    with open(args.out, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(rust(modules, args.copies, args.go_version, args.go_sdk))


if __name__ == "__main__":
    main(sys.argv)
