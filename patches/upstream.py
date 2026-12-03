# Copyright 2026 devhusdk
"""Reports patches whose upstream fix has shipped in a release.

Each patch under patches/ names its upstream change in a header line above the
diff, which every patch tool skips:

    Upstream: bazelbuild/rules_rust#4390
    Upstream: aran/rules_flutter@b12fd3fbfb130bb1b90ba03c790f3a8ce101363f
    Upstream: none (rules_dx only: gates the toolchains behind //config:toolchains_on)
    Upstream: fixed upstream in v0.9.0

A header may name several refs separated by commas. A ref is a pull request, an
issue, or a full commit sha for a fix that landed without a pull request. The
report lists refs whose pull request is merged, or closed by the commit that
landed it, and contained in a release tag, merged bazelbuild/bazel-central-registry
pull requests, commits contained in a release tag, patches marked fixed in a
release, refs that were closed without a merge, and patches with no header.
It also lists README.md rows whose `Consumer fix: #N` issue in rules_dx is closed.

A carry is rules_dx code that stands in for an upstream fix, such as extra
toolchain args. It names the fix in a comment line of a BUILD or .bzl file,
which the report reads like a patch header:

    # Upstream: hermeticbuild/hermetic-llvm#973
"""

import json
import os
import re
import sys
import urllib.error
import urllib.request
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Protocol

_HEADER = re.compile(r"^Upstream:\s*(.+?)\s*$")
_CARRY = re.compile(r"^\s*#\s*Upstream:\s*(.+?)\s*$")
_REF = re.compile(r"^([\w.-]+/[\w.-]+)#(\d+)$")
_COMMIT = re.compile(r"^([\w.-]+/[\w.-]+)@([0-9a-f]{40})$")
_FIXED = re.compile(r"^fixed upstream in (\S+)$")
_CONSUMER_FIX = re.compile(r"Consumer fix: #(\d+)")
_REPO = "devhusdk/rules_dx"
_DIFF_START = ("--- ", "diff ")

_RECENT = 20
_NOT_FOUND = 404
_UNPROCESSABLE = 422
_ROW_CELLS = 4

Json = Any
Ref = int | str
State = tuple[str, str | None]

_SHIPS_ON_MERGE = ("bazelbuild/bazel-central-registry",)


class Api(Protocol):
    """Read access to the GitHub REST API."""

    def get(self, path: str) -> Json | None:
        """Return the decoded JSON at path, or None when it does not exist."""
        ...


@dataclass
class Findings:
    """The report lines collected for each section, in discovery order."""

    released: list[str] = field(default_factory=list)
    closed: list[str] = field(default_factory=list)
    missing: list[str] = field(default_factory=list)
    bad: list[str] = field(default_factory=list)


def header(text: str) -> str | None:
    """Return the Upstream value of a patch, or None when it has none.

    Only lines before the first diff line count, so a diff that adds an
    `Upstream:` line does not count as a header.
    """
    for line in text.splitlines():
        if line.startswith(_DIFF_START):
            return None
        match = _HEADER.match(line)
        if match:
            return str(match.group(1))
    return None


def carry_headers(text: str) -> list[str]:
    """Return the value of every `# Upstream:` comment line in a BUILD or .bzl file."""
    return [match.group(1) for match in map(_CARRY.match, text.splitlines()) if match]


def is_carry_file(name: str) -> bool:
    """Return whether a file name is one that may hold carry markers."""
    base = name.replace(os.sep, "/").rpartition("/")[2]
    return base in ("BUILD", "BUILD.bazel") or base.endswith(".bzl")


def refs(value: str) -> list[tuple[str, Ref]]:
    """Return [(repo, number or sha)] for a header value; [] for `none (...)`.

    Raises ValueError for a value that is neither, so a typo does not read as
    "no upstream".
    """
    if value.startswith("none"):
        if not re.match(r"^none \(.+\)$", value):
            msg = f"'none' needs a reason in parentheses: {value!r}"
            raise ValueError(msg)
        return []
    found: list[tuple[str, Ref]] = []
    for part in value.split(","):
        match = _REF.match(part.strip())
        if match:
            found.append((match.group(1), int(match.group(2))))
            continue
        match = _COMMIT.match(part.strip())
        if not match:
            msg = (
                f"not an owner/repo#N ref or owner/repo@<40-hex sha>: {part.strip()!r}"
            )
            raise ValueError(msg)
        found.append((match.group(1), match.group(2)))
    return found


class GitHub:
    """Minimal GitHub REST client. Reads GH_TOKEN or GITHUB_TOKEN when set."""

    def __init__(self, token: str | None) -> None:
        """Remember the token to authenticate with, if any."""
        self._token = token

    def get(self, path: str) -> Json | None:
        """Return the decoded JSON at path, or None on a 404."""
        headers = {
            "Accept": "application/vnd.github+json",
            "User-Agent": "rules_dx-patch-upstream",
        }
        token = self._token
        if token is not None and token != "":
            headers["Authorization"] = "Bearer " + token
        try:
            with urllib.request.urlopen(
                urllib.request.Request(
                    "https://api.github.com" + path, headers=headers
                ),
                timeout=30,
            ) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code == _NOT_FOUND:
                return None
            raise


def shipped_in(api: Api, repo: str, sha: str, merged_at: str) -> str | None:
    """Return the newest release or tag of repo that contains sha, else None."""
    releases = api.get(f"/repos/{repo}/releases?per_page={_RECENT}") or []
    names: list[str] = [
        r["tag_name"] for r in releases if not r["draft"] and not r["prerelease"]
    ]
    if names:
        names = [
            r["tag_name"]
            for r in releases
            if not r["draft"]
            and not r["prerelease"]
            and (r.get("published_at") or "") >= merged_at
        ]
    else:
        names = [
            t["name"] for t in api.get(f"/repos/{repo}/tags?per_page={_RECENT}") or []
        ]
    for name in names:
        compare = api.get(f"/repos/{repo}/compare/{name}...{sha}")
        if compare and compare["status"] in ("behind", "identical"):
            return name
    return None


def status(api: Api, repo: str, number: int) -> State:
    """Return ("released", tag), ("closed", None) or ("open", None) for a ref."""
    issue = api.get(f"/repos/{repo}/issues/{number}")
    if issue is None:
        msg = f"{repo}#{number} does not exist"
        raise ValueError(msg)
    if issue["state"] == "open":
        return ("open", None)
    if "pull_request" not in issue:
        return ("closed", None)
    pull = api.get(f"/repos/{repo}/pulls/{number}")
    if pull is None:
        msg = f"{repo}#{number} does not exist"
        raise ValueError(msg)
    if pull["merged"] and repo in _SHIPS_ON_MERGE:
        return ("released", "the BCR")
    if pull["merged"]:
        sha, merged_at = pull["merge_commit_sha"], pull["merged_at"]
    else:
        landed = landed_commit(api, repo, number)
        if landed is None:
            return ("closed", None)
        sha, merged_at = landed
    tag = shipped_in(api, repo, sha, merged_at)
    return ("released", tag) if tag is not None else ("open", None)


def commit_status(api: Api, repo: str, sha: str) -> State:
    """Return ("released", tag) or ("open", None) for a commit ref."""
    try:
        commit = api.get(f"/repos/{repo}/commits/{sha}")
    except urllib.error.HTTPError as error:
        if error.code != _UNPROCESSABLE:
            raise
        commit = None
    if commit is None:
        msg = f"{repo}@{sha} does not exist"
        raise ValueError(msg)
    tag = shipped_in(api, repo, sha, commit["commit"]["committer"]["date"])
    return ("released", tag) if tag is not None else ("open", None)


def landed_commit(api: Api, repo: str, number: int) -> tuple[str, str] | None:
    """Return (sha, closed_at) when a commit closed the pull request, else None.

    Repositories that import pull requests with Copybara, such as Bazel, land
    them as a separate commit and close the pull request unmerged.
    """
    events = api.get(f"/repos/{repo}/issues/{number}/events?per_page=100") or []
    for event in reversed(events):
        if event.get("event") == "closed" and event.get("commit_id"):
            return (str(event["commit_id"]), str(event["created_at"]))
    return None


def patch_files(root: str) -> list[str]:
    """Return every .patch file under root, sorted."""
    return sorted(str(path) for path in Path(root).rglob("*.patch") if path.is_file())


def carry_files(workspace: str) -> list[str]:
    """Return every BUILD and .bzl file under workspace, sorted.

    Skips hidden directories, Bazel's convenience symlinks and node_modules.
    """
    found: list[str] = []
    for directory, dirs, files in os.walk(workspace):
        dirs[:] = [
            d for d in dirs if not d.startswith((".", "bazel-")) and d != "node_modules"
        ]
        found.extend(
            str(Path(directory) / name) for name in files if is_carry_file(name)
        )
    return sorted(found)


def _state(api: Api, repo: str, ref: Ref) -> State:
    """Return the state of one issue, pull request or commit ref."""
    if isinstance(ref, str):
        return commit_status(api, repo, ref)
    return status(api, repo, ref)


def released_tags(
    api: Api, workspace: str, names: Sequence[str]
) -> dict[str, list[str]]:
    """Return the releases that carry the fix of each fully released patch."""
    found: dict[str, list[str]] = {}
    for name in names:
        value = header((Path(workspace) / name).read_text(encoding="utf-8"))
        if value is None:
            continue
        fixed = _FIXED.match(value)
        if fixed:
            found[name] = [fixed.group(1)]
            continue
        try:
            states = [_state(api, repo, ref) for repo, ref in refs(value)]
        except ValueError:
            continue
        if states and all(state == "released" for state, _ in states):
            found[name] = [tag for _, tag in states if tag is not None]
    return found


def _classify(api: Api, name: str, value: str, findings: Findings) -> None:
    """Append one header or carry value of file name to its report section."""
    fixed = _FIXED.match(value)
    if fixed:
        findings.released.append(f"- `{name}`: fixed in {fixed.group(1)}")
        return
    try:
        found = refs(value)
    except ValueError as error:
        findings.bad.append(f"- `{name}`: {error}")
        return
    for repo, ref in found:
        try:
            state, tag = _state(api, repo, ref)
        except ValueError as error:
            findings.bad.append(f"- `{name}`: {error}")
            continue
        if isinstance(ref, str):
            label = f"{repo}@{ref[:7]}"
            link = f"https://github.com/{repo}/commit/{ref}"
        else:
            label = f"{repo}#{ref}"
            link = f"https://github.com/{repo}/pull/{ref}"
        if state == "released":
            findings.released.append(f"- `{name}`: [{label}]({link}) is in {tag}")
        elif state == "closed":
            findings.closed.append(f"- `{name}`: [{label}]({link})")


def consumer_fixes(text: str) -> list[tuple[str, int]]:
    """Return [(row, issue number)] for each README table row naming a consumer fix."""
    found: list[tuple[str, int]] = []
    for line in text.splitlines():
        cells = line.split(" | ", _ROW_CELLS - 1)
        match = _CONSUMER_FIX.search(line)
        if match and len(cells) == _ROW_CELLS and cells[0].startswith("| `"):
            found.append((f"{cells[0][2:]} {cells[2]}", int(match.group(1))))
    return found


def closed_consumer_fixes(api: Api, root: str) -> list[str]:
    """Return a report line for each README row whose consumer fix issue is closed."""
    path = Path(root) / "README.md"
    if not path.exists():
        return []
    rows = consumer_fixes(path.read_text(encoding="utf-8"))
    states: dict[int, str] = {}
    lines = []
    for row, number in rows:
        if number not in states:
            issue = api.get(f"/repos/{_REPO}/issues/{number}")
            states[number] = issue["state"] if issue else "missing"
        if states[number] != "open":
            lines.append(
                f"- {row}: [#{number}](https://github.com/{_REPO}/issues/{number})"
                f" is {states[number]}"
            )
    return lines


def _relative(path: str, workspace: str) -> str:
    """Return path relative to workspace with forward slashes."""
    return os.path.relpath(path, workspace).replace(os.sep, "/")


def report(api: Api, root: str) -> str:
    """Return the Markdown report, or "" when nothing needs a person.

    root is the patches directory; carries are read from its parent, the
    workspace. A file without a carry marker is never listed as missing one.
    """
    findings = Findings()
    workspace = str(Path(root).parent)
    for path in patch_files(root):
        name = _relative(path, workspace)
        value = header(Path(path).read_text(encoding="utf-8"))
        if value is None:
            findings.missing.append(f"- `{name}`")
            continue
        _classify(api, name, value, findings)
    for path in carry_files(workspace):
        name = _relative(path, workspace)
        values = carry_headers(Path(path).read_text(encoding="utf-8"))
        for value in values:
            _classify(api, name, value, findings)
    sections = [
        (
            "Upstream fix released: bump the module and delete the patch or carry",
            findings.released,
        ),
        (
            "Upstream ref closed without a merge: find where the fix went",
            findings.closed,
        ),
        ("No `Upstream:` header", findings.missing),
        ("Unreadable `Upstream:` header", findings.bad),
        (
            (
                "Consumer fix issue closed while the patch is applied: "
                "reclassify as Root only or name an open issue"
            ),
            closed_consumer_fixes(api, root),
        ),
    ]
    out = []
    for title, lines in sections:
        if lines:
            out.append("## {}\n\n{}\n".format(title, "\n".join(lines)))
    return "\n".join(out)


def main(argv: Sequence[str]) -> None:
    """Print the report, or write the released tags when given --released."""
    workspace = os.environ.get("BUILD_WORKSPACE_DIRECTORY", ".")
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if list(argv[1:2]) == ["--released"]:
        found = released_tags(GitHub(token), workspace, argv[3:])
        with Path(argv[2]).open("w", encoding="utf-8", newline="\n") as handle:
            json.dump(found, handle, indent=2, sort_keys=True)
        return
    root = argv[1] if len(argv) > 1 else str(Path(workspace) / "patches")
    sys.stdout.buffer.write(report(GitHub(token), root).encode("utf-8"))


if __name__ == "__main__":
    main(sys.argv)
