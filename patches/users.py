"""Writes the Rust source that embeds the patches dx generate gives consumers."""

import argparse
import json
import re
import sys

_OVERRIDE = re.compile(r"\nsingle_version_override\((.*?)\n\)", re.S)
_DEP = re.compile(r'bazel_dep\(name = "([^"]+)", version = "([^"]+)"')
_LABEL = re.compile(r'"//patches/([^:"]+):([^"]+\.patch)"')


def patched_modules(module_text):
    """Returns [(module, version, patch_strip, [(package, file)], has_patch_cmds)] in MODULE.bazel order."""
    deps = dict(_DEP.findall(module_text))
    found = []
    for body in _OVERRIDE.findall(module_text):
        name = re.search(r'module_name = "([^"]+)"', body).group(1)
        labels = _LABEL.findall(body)
        if not labels:
            continue
        version = re.search(r'\n    version = "([^"]+)"', body)
        strip = re.search(r"patch_strip = (\d+)", body)
        found.append(
            (
                name,
                version.group(1) if version else deps[name],
                int(strip.group(1)) if strip else 0,
                labels,
                "patch_cmds" in body,
            )
        )
    return found


def plan(module_text, users, opt_in, root_only_modules, root_only_patches):
    """Returns [(module, version, patch_strip, opt_in, [(package, file)])] for consumers, or exits on a gap or a stale entry."""
    modules = patched_modules(module_text)
    patched = {name for name, _, _, _, _ in modules}
    for listed, names in (
        ("USER_MODULES", users),
        ("OPT_IN_MODULES", opt_in),
        ("ROOT_ONLY_MODULES", root_only_modules),
    ):
        for name in sorted(set(names) - patched):
            raise SystemExit(
                "patches/users.bzl: %s lists %s, which MODULE.bazel does not patch"
                % (listed, name)
            )
    applied = {
        "%s/%s" % (name, file) for name, _, _, labels, _ in modules for _, file in labels
    }
    for patch in sorted(set(root_only_patches) - applied):
        raise SystemExit(
            "patches/users.bzl: ROOT_ONLY_PATCHES lists %s, which MODULE.bazel does not apply"
            % patch
        )
    out = []
    for name, version, strip, labels, cmds in modules:
        if name in root_only_modules:
            continue
        if name not in users:
            raise SystemExit(
                "patches/users.bzl: MODULE.bazel patches %s; list it in USER_MODULES or ROOT_ONLY_MODULES"
                % name
            )
        if cmds:
            raise SystemExit(
                "patches/users.bzl: the %s override has patch_cmds, which consumers cannot get"
                % name
            )
        kept = [
            (package, file)
            for package, file in labels
            if "%s/%s" % (name, file) not in root_only_patches
        ]
        if kept:
            out.append((name, version, strip, name in opt_in, kept))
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
    parser.add_argument("--opt-in", action="append", default=[])
    parser.add_argument("--root-only-module", action="append", default=[])
    parser.add_argument("--root-only-patch", action="append", default=[])
    parser.add_argument("--go-version", required=True)
    parser.add_argument("--go-sdk", action="append", default=[])
    args = parser.parse_args(argv[1:])
    with open(args.module, encoding="utf-8") as handle:
        module_text = handle.read()
    modules = plan(
        module_text,
        set(args.user),
        set(args.opt_in),
        set(args.root_only_module),
        set(args.root_only_patch),
    )
    with open(args.out, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(rust(modules, args.copies, args.go_version, args.go_sdk))


if __name__ == "__main__":
    main(sys.argv)
