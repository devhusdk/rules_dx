"""Reports patches whose upstream fix has shipped in a release."""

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
_VERSION_TAG = re.compile(r"^v?\d")
_PREFIXED_VERSION = re.compile(r"\d+\.\d+")
_FIXED = re.compile(r"^fixed upstream in (\S+)$")
_LOCAL = re.compile(r"^none \(rules_dx only: \S.*\)$")
_HELD = re.compile(r"^held \([\w.-]+/[\w.-]+\)$")
_CONSUMER_FIX = re.compile(r"Consumer fix: #(\d+)")
_REPO = "devhusdk/rules_dx"
_DIFF_START = ("--- ", "diff ")

_RECENT = 20
_NOT_FOUND = 404
_UNPROCESSABLE = 422
_ROW_CELLS = 4
_RELEASED_MIN_ARGC = 3

Json = Any
Ref = int | str
State = tuple[str, str | None]
Entry = tuple[str, Ref, State]

_SHIPS_ON_MERGE = ("bazelbuild/bazel-central-registry",)

_OPEN_ISSUE = "open issue"
_CLOSED_ISSUE = "closed issue"
_ISSUE_STATES = (_OPEN_ISSUE, _CLOSED_ISSUE)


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
    consumer: list[str] = field(default_factory=list)


def header(text: str) -> str | None:
    """Return the Upstream value of a patch, or None when it has none."""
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
    """Return [(repo, number or sha)] for a header value, or [] for none and held."""
    if value == "none" or value.startswith(("none ", "none(")):
        if not _LOCAL.match(value):
            msg = f"not 'none (rules_dx only: <reason>)': {value!r}"
            raise ValueError(msg)
        return []
    found: list[tuple[str, Ref]] = []
    for part in value.split(","):
        if _HELD.match(part.strip()):
            continue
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


def module_tags(names: list[str]) -> list[str]:
    """Return the version tags among names, else the prefixed versions among them.

    hermetic-llvm publishes toolchain builds such as `llvm-22.1.8-5` next to its
    `v0.8.27` module releases, and hermetic-launcher `binaries-*`; a fix that only
    such a build carries is not in a version a module can be bumped to. A repository
    whose module releases all have a prefix, such as `release-1.12.2`, keeps them.
    A snapshot such as hermeticbuild/rules_rust `source-<sha>` names no version, so
    it is never a release.
    """
    versions = [name for name in names if _VERSION_TAG.match(name)]
    return versions or [name for name in names if _PREFIXED_VERSION.search(name)]


def shipped_in(api: Api, repo: str, sha: str, merged_at: str) -> str | None:
    """Return the oldest release of repo that contains sha, else None.

    The oldest one, so that `dx update` drops the patch on a bump to any release
    from it on, not only to the newest.
    """
    releases = [
        r
        for r in api.get(f"/repos/{repo}/releases?per_page={_RECENT}") or []
        if not r["draft"] and not r["prerelease"]
    ]
    if releases:
        tags = set(module_tags([r["tag_name"] for r in releases]))
        names: list[str] = [
            str(r["tag_name"])
            for r in sorted(releases, key=lambda r: r.get("published_at") or "")
            if r["tag_name"] in tags and (r.get("published_at") or "") >= merged_at
        ]
    else:
        tags_newest_first = api.get(f"/repos/{repo}/tags?per_page={_RECENT}") or []
        names = module_tags([t["name"] for t in reversed(tags_newest_first)])
    for name in names:
        compare = api.get(f"/repos/{repo}/compare/{name}...{sha}")
        if compare and compare["status"] in ("behind", "identical"):
            return name
    return None


def status(api: Api, repo: str, number: int) -> State:
    """Return the state of a pull request or issue ref.

    ("released", tag), ("closed", None) or ("open", None) for a pull request, and
    (_OPEN_ISSUE, None) or (_CLOSED_ISSUE, None) for an issue.
    """
    issue = api.get(f"/repos/{repo}/issues/{number}")
    if issue is None:
        msg = f"{repo}#{number} does not exist"
        raise ValueError(msg)
    if "pull_request" not in issue:
        return (_OPEN_ISSUE if issue["state"] == "open" else _CLOSED_ISSUE, None)
    if issue["state"] == "open":
        return ("open", None)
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
    """Return (sha, closed_at) when a commit closed the pull request, else None."""
    events = api.get(f"/repos/{repo}/issues/{number}/events?per_page=100") or []
    for event in reversed(events):
        if event.get("event") == "closed" and event.get("commit_id"):
            return (str(event["commit_id"]), str(event["created_at"]))
    return None


def patch_files(root: str) -> list[str]:
    """Return every .patch file under root, sorted."""
    return sorted(str(path) for path in Path(root).rglob("*.patch") if path.is_file())


def carry_files(workspace: str) -> list[str]:
    """Return every BUILD and .bzl file under workspace, sorted."""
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


def fix_states(entries: list[Entry]) -> list[Entry]:
    """Return the refs of a header that decide whether its fix has shipped.

    A header names an issue until there is a pull request, and often keeps it
    next to the pull request. Then the pull requests and commits decide: the
    issue may stay open, or close without one, after the fix merged. A header
    with only issues reports a closed one as closed.
    """
    fixes = [entry for entry in entries if entry[2][0] not in _ISSUE_STATES]
    if fixes:
        return fixes
    return [
        (repo, ref, ("closed" if state == _CLOSED_ISSUE else "open", None))
        for repo, ref, (state, _) in entries
    ]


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
            entries = [(repo, ref, _state(api, repo, ref)) for repo, ref in refs(value)]
        except ValueError:
            continue
        states = [state for _, _, state in fix_states(entries)]
        held = any(_HELD.match(part.strip()) for part in value.split(","))
        if states and not held and all(state == "released" for state, _ in states):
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
    entries: list[Entry] = []
    for repo, ref in found:
        try:
            entries.append((repo, ref, _state(api, repo, ref)))
        except ValueError as error:
            findings.bad.append(f"- `{name}`: {error}")
    for repo, ref, (state, tag) in fix_states(entries):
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


def collect(api: Api, root: str) -> Findings:
    """Return the report lines of every patch, carry and README row under root."""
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
    findings.consumer = closed_consumer_fixes(api, root)
    return findings


def report(api: Api, root: str) -> str:
    """Return the Markdown report, or "" when nothing needs a person."""
    findings = collect(api, root)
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
            findings.consumer,
        ),
    ]
    out = []
    for title, lines in sections:
        if lines:
            body = "\n".join(lines)
            out.append(f"## {title}\n\n{body}\n")
    return "\n".join(out)


def main(argv: Sequence[str]) -> None:
    """Print the report, or write the released tags when given --released."""
    workspace = os.environ.get("BUILD_WORKSPACE_DIRECTORY", ".")
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if list(argv[1:2]) == ["--released"]:
        if len(argv) < _RELEASED_MIN_ARGC:
            msg = "usage: upstream.py --released <out.json> [<patch>...]"
            raise SystemExit(msg)
        found = released_tags(GitHub(token), workspace, argv[3:])
        with Path(argv[2]).open("w", encoding="utf-8", newline="\n") as handle:
            json.dump(found, handle, indent=2, sort_keys=True)
        return
    root = argv[1] if len(argv) > 1 else str(Path(workspace) / "patches")
    sys.stdout.buffer.write(report(GitHub(token), root).encode("utf-8"))


if __name__ == "__main__":
    main(sys.argv)
