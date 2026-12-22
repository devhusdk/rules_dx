"""Tests for upstream."""

import tempfile
from pathlib import Path

import pytest
import upstream


class FakeGitHub:
    """Provide fake git hub."""

    def __init__(self, responses: dict[str, upstream.Json]) -> None:
        """Initialize the instance."""
        self._responses = responses

    def get(self, path: str) -> upstream.Json | None:
        """Return the canned response for path."""
        return self._responses.get(path)


def _write(root: str, name: str, text: str) -> None:
    """Write text to name under root, creating parent directories."""
    path = Path(root) / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


class TestHeader:
    """Tests for header."""

    def test_reads_header_above_diff(self) -> None:
        """Check reads header above diff."""
        text = "Fixes a thing.\nUpstream: a/b#1, c/d#2\n--- a/x\n+++ b/x\n"
        assert upstream.header(text) == "a/b#1, c/d#2"
        assert upstream.refs("a/b#1, c/d#2") == [("a/b", 1), ("c/d", 2)]

    def test_ignores_upstream_line_inside_diff(self) -> None:
        """Check ignores upstream line inside diff."""
        assert upstream.header("--- a/x\n+++ b/x\n+Upstream: a/b#1\n") is None

    @pytest.mark.parametrize(
        "value",
        [
            "none (rules_dx only: names our toolchain)",
            "none (rules_dx only: resets a flag (see //config:x), as a/b#1 does)",
        ],
    )
    def test_none_with_a_rules_dx_only_reason_has_no_ref(self, value: str) -> None:
        """Check a rules_dx only reason is read, also when it names a ref."""
        assert upstream.refs(value) == []

    @pytest.mark.parametrize(
        "value",
        [
            "none",
            "none ()",
            "none (upstream archived)",
            "none (rules_dx only)",
            "none (rules_dx only:)",
            "none (rules_dx only: )",
            "none (rules_dx-only: names our toolchain)",
            "none (rules_dx only: names our toolchain",
            "none(rules_dx only: names our toolchain)",
            "none rules_dx only: names our toolchain",
        ],
    )
    def test_none_without_a_rules_dx_only_reason_is_unreadable(
        self, value: str
    ) -> None:
        """Check every other none is refused with the form to write."""
        with pytest.raises(ValueError, match="rules_dx only: <reason>"):
            upstream.refs(value)

    def test_url_is_not_a_ref(self) -> None:
        """Check a pull request url is refused."""
        with pytest.raises(ValueError, match="not an owner/repo#N ref"):
            upstream.refs("https://github.com/a/b/pull/1")

    def test_held_names_an_unposted_fix_without_a_ref(self) -> None:
        """Check a held part adds no ref and needs an owner/repo."""
        assert upstream.refs("held (o/r)") == []
        assert upstream.refs("a/b#1, held (o/r)") == [("a/b", 1)]
        with pytest.raises(ValueError, match="not an owner/repo#N ref"):
            upstream.refs("held")
        with pytest.raises(ValueError, match="not an owner/repo#N ref"):
            upstream.refs("held (rules_dx only)")

    def test_released_without_an_output_path_prints_usage(self) -> None:
        """Check --released without an output path exits with usage."""
        with pytest.raises(SystemExit, match=r"usage: upstream\.py --released"):
            upstream.main(["upstream.py", "--released"])

    def test_owner_starting_with_none_is_a_ref(self) -> None:
        """Check an owner whose name starts with none parses as a ref."""
        assert upstream.refs("nonebot/nonebot2#7") == [("nonebot/nonebot2", 7)]

    def test_commit_ref_needs_full_lowercase_sha(self) -> None:
        """Check commit ref needs full lowercase sha."""
        sha = "b12fd3fbfb130bb1b90ba03c790f3a8ce101363f"
        assert upstream.refs(f"a/b@{sha}, c/d#2") == [("a/b", sha), ("c/d", 2)]
        with pytest.raises(ValueError, match="not an owner/repo#N ref"):
            upstream.refs("a/b@b12fd3f")
        with pytest.raises(ValueError, match="not an owner/repo#N ref"):
            upstream.refs("a/b@" + sha.upper())

    def test_carry_headers(self) -> None:
        """Check carry headers."""
        text = (
            "# Upstream: a/b#1\n    #Upstream:  c/d#2 \n"
            "# Upstream prebuilt on linux\nUpstream: e/f#3\n"
        )
        assert upstream.carry_headers(text) == ["a/b#1", "c/d#2"]
        assert upstream.is_carry_file("BUILD")
        assert upstream.is_carry_file("BUILD.bazel")
        assert upstream.is_carry_file("defs.bzl")
        assert not upstream.is_carry_file("notes.txt")


def _release(tag: str, published_at: str) -> upstream.Json:
    """Return a published release of tag as the releases API lists it."""
    return {
        "tag_name": tag,
        "draft": False,
        "prerelease": False,
        "published_at": published_at,
    }


class TestShippedIn:
    """Tests for shipped_in."""

    def test_names_the_oldest_release_with_the_fix(self) -> None:
        """Check a bump to the first release with the fix can drop the patch."""
        api = FakeGitHub(
            {
                "/repos/o/r/releases?per_page=20": [
                    _release("v3", "2026-04-01T00:00:00Z"),
                    _release("v2", "2026-03-01T00:00:00Z"),
                    _release("v1", "2026-01-01T00:00:00Z"),
                ],
                "/repos/o/r/compare/v3...abc": {"status": "behind"},
                "/repos/o/r/compare/v2...abc": {"status": "behind"},
            }
        )
        assert upstream.shipped_in(api, "o/r", "abc", "2026-02-01T00:00:00Z") == "v2"

    def test_skips_side_artifact_releases(self) -> None:
        """Check a toolchain build next to module releases is no module release."""
        api = FakeGitHub(
            {
                "/repos/o/r/releases?per_page=20": [
                    _release("llvm-22.1.8-5", "2026-04-01T00:00:00Z"),
                    _release("v0.8.27", "2026-03-01T00:00:00Z"),
                ],
                "/repos/o/r/compare/llvm-22.1.8-5...abc": {"status": "behind"},
                "/repos/o/r/compare/v0.8.27...abc": {"status": "ahead"},
            }
        )
        assert upstream.shipped_in(api, "o/r", "abc", "2026-02-01T00:00:00Z") is None

    def test_keeps_prefixed_releases_when_none_is_a_version(self) -> None:
        """Check a repository that prefixes every release tag still reports one."""
        api = FakeGitHub(
            {
                "/repos/o/r/releases?per_page=20": [
                    _release("release-1.12.2", "2026-03-01T00:00:00Z"),
                ],
                "/repos/o/r/compare/release-1.12.2...abc": {"status": "behind"},
            }
        )
        assert (
            upstream.shipped_in(api, "o/r", "abc", "2026-02-01T00:00:00Z")
            == "release-1.12.2"
        )

    def test_skips_snapshot_releases(self) -> None:
        """Check a source snapshot release is no module release."""
        sha = "2ea8d0ade7437669b56f41d407a8598669447ffe"
        api = FakeGitHub(
            {
                "/repos/o/r/releases?per_page=20": [
                    _release(f"source-{sha}", "2026-03-01T00:00:00Z"),
                ],
                "/repos/o/r/tags?per_page=20": [{"name": f"source-{sha}"}],
                f"/repos/o/r/compare/source-{sha}...abc": {"status": "behind"},
            }
        )
        assert upstream.shipped_in(api, "o/r", "abc", "2026-02-01T00:00:00Z") is None

    def test_tags_oldest_first_without_releases(self) -> None:
        """Check a repository with only tags names the oldest tag with the fix."""
        api = FakeGitHub(
            {
                "/repos/o/r/releases?per_page=20": [],
                "/repos/o/r/tags?per_page=20": [
                    {"name": "0.3"},
                    {"name": "0.2"},
                    {"name": "0.1"},
                ],
                "/repos/o/r/compare/0.3...abc": {"status": "behind"},
                "/repos/o/r/compare/0.2...abc": {"status": "behind"},
                "/repos/o/r/compare/0.1...abc": {"status": "ahead"},
            }
        )
        assert upstream.shipped_in(api, "o/r", "abc", "2026-02-01T00:00:00Z") == "0.2"


class TestReport:
    """Tests for report."""

    def test_sorts_patches_by_upstream_state(self) -> None:
        """Check sorts patches by upstream state."""
        api = FakeGitHub(
            {
                "/repos/o/r/issues/1": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/1": {
                    "merged": True,
                    "merge_commit_sha": "abc",
                    "merged_at": "2026-02-01T00:00:00Z",
                },
                "/repos/o/r/releases?per_page=20": [
                    {
                        "tag_name": "v2",
                        "draft": False,
                        "prerelease": False,
                        "published_at": "2026-03-01T00:00:00Z",
                    },
                    {
                        "tag_name": "v1",
                        "draft": False,
                        "prerelease": False,
                        "published_at": "2026-01-01T00:00:00Z",
                    },
                ],
                "/repos/o/r/compare/v2...abc": {"status": "behind"},
                "/repos/o/r/issues/2": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/2": {"merged": False},
                "/repos/o/r/issues/2/events?per_page=100": [
                    {"event": "closed", "commit_id": None}
                ],
                "/repos/o/r/issues/3": {"state": "open", "pull_request": {}},
                "/repos/o/r/issues/5": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/5": {"merged": False},
                "/repos/o/r/issues/5/events?per_page=100": [
                    {
                        "event": "labeled",
                        "commit_id": None,
                        "created_at": "2026-02-01T00:00:00Z",
                    },
                    {
                        "event": "closed",
                        "commit_id": "c0de",
                        "created_at": "2026-02-02T00:00:00Z",
                    },
                ],
                "/repos/o/r/compare/v2...c0de": {"status": "behind"},
                "/repos/t/r/issues/4": {"state": "closed", "pull_request": {}},
                "/repos/t/r/pulls/4": {
                    "merged": True,
                    "merge_commit_sha": "def",
                    "merged_at": "2026-02-01T00:00:00Z",
                },
                "/repos/t/r/releases?per_page=20": [],
                "/repos/t/r/tags?per_page=20": [{"name": "0.1"}],
                "/repos/t/r/compare/0.1...def": {"status": "ahead"},
                "/repos/o/r/commits/" + "1" * 40: {
                    "commit": {"committer": {"date": "2026-02-01T00:00:00Z"}}
                },
                "/repos/o/r/compare/v2..." + "1" * 40: {"status": "behind"},
                "/repos/bazelbuild/bazel-central-registry/issues/7": {
                    "state": "closed",
                    "pull_request": {},
                },
                "/repos/bazelbuild/bazel-central-registry/pulls/7": {"merged": True},
                "/repos/bazelbuild/bazel-central-registry/issues/8": {
                    "state": "open",
                    "pull_request": {},
                },
                "/repos/o/r/commits/" + "2" * 40: {
                    "commit": {"committer": {"date": "2026-04-01T00:00:00Z"}}
                },
            }
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = str(Path(tmp) / "patches")
            _write(root, "m/released.patch", "Upstream: o/r#1\n--- a/x\n")
            _write(root, "m/closed.patch", "Upstream: o/r#2\n--- a/x\n")
            _write(root, "m/landed.patch", "Upstream: o/r#5\n--- a/x\n")
            _write(root, "m/open.patch", "Upstream: o/r#3, t/r#4\n--- a/x\n")
            _write(
                root,
                "m/local.patch",
                "Upstream: none (rules_dx only: names our toolchain)\n--- a/x\n",
            )
            _write(root, "m/bare.patch", "Upstream: none\n--- a/x\n")
            _write(
                root, "m/fixed.patch", "Upstream: fixed upstream in v0.9.0\n--- a/x\n"
            )
            _write(root, "m/missing.patch", "--- a/x\n")
            _write(
                root,
                "m/bcr.patch",
                "Upstream: bazelbuild/bazel-central-registry#7\n--- a/x\n",
            )
            _write(
                root,
                "m/bcr_open.patch",
                "Upstream: bazelbuild/bazel-central-registry#8\n--- a/x\n",
            )
            _write(root, "m/commit.patch", f"Upstream: o/r@{'1' * 40}\n--- a/x\n")
            _write(root, "m/unreleased.patch", f"Upstream: o/r@{'2' * 40}\n--- a/x\n")
            _write(root, "m/unknown.patch", f"Upstream: o/r@{'3' * 40}\n--- a/x\n")
            found = upstream.collect(api, root)
        assert found == upstream.Findings(
            released=[
                (
                    "- `patches/m/bcr.patch`: [bazelbuild/bazel-central-registry#7]"
                    "(https://github.com/bazelbuild/bazel-central-registry/pull/7) "
                    "is in the BCR"
                ),
                (
                    "- `patches/m/commit.patch`: "
                    f"[o/r@1111111](https://github.com/o/r/commit/{'1' * 40}) is in v2"
                ),
                "- `patches/m/fixed.patch`: fixed in v0.9.0",
                "- `patches/m/landed.patch`: [o/r#5](https://github.com/o/r/pull/5) is in v2",
                "- `patches/m/released.patch`: [o/r#1](https://github.com/o/r/pull/1) is in v2",
            ],
            closed=[
                "- `patches/m/closed.patch`: [o/r#2](https://github.com/o/r/pull/2)"
            ],
            missing=["- `patches/m/missing.patch`"],
            bad=[
                "- `patches/m/bare.patch`: not 'none (rules_dx only: <reason>)': 'none'",
                f"- `patches/m/unknown.patch`: o/r@{'3' * 40} does not exist",
            ],
        )

    def test_released_tags_name_the_release_of_every_ref(self) -> None:
        """Check released tags name the release of every ref."""
        api = FakeGitHub(
            {
                "/repos/o/r/issues/1": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/1": {
                    "merged": True,
                    "merge_commit_sha": "abc",
                    "merged_at": "2026-02-01T00:00:00Z",
                },
                "/repos/o/r/releases?per_page=20": [
                    {
                        "tag_name": "v2",
                        "draft": False,
                        "prerelease": False,
                        "published_at": "2026-03-01T00:00:00Z",
                    },
                ],
                "/repos/o/r/compare/v2...abc": {"status": "behind"},
                "/repos/o/r/issues/3": {"state": "open", "pull_request": {}},
                "/repos/bazelbuild/bazel-central-registry/issues/7": {
                    "state": "closed",
                    "pull_request": {},
                },
                "/repos/bazelbuild/bazel-central-registry/pulls/7": {"merged": True},
            }
        )
        with tempfile.TemporaryDirectory() as tmp:
            _write(tmp, "patches/m/one.patch", "Upstream: o/r#1\n--- a/x\n")
            _write(
                tmp,
                "patches/m/two.patch",
                "Upstream: o/r#1, bazelbuild/bazel-central-registry#7\n--- a/x\n",
            )
            _write(tmp, "patches/m/part.patch", "Upstream: o/r#1, o/r#3\n--- a/x\n")
            _write(tmp, "patches/m/held.patch", "Upstream: o/r#1, held (h/r)\n")
            _write(tmp, "patches/m/fixed.patch", "Upstream: fixed upstream in v0.9.0\n")
            _write(
                tmp,
                "patches/m/local.patch",
                "Upstream: none (rules_dx only: names our toolchain)\n",
            )
            _write(tmp, "patches/m/bad.patch", "Upstream: see docs\n")
            _write(tmp, "patches/m/missing.patch", "--- a/x\n")
            names = [
                f"patches/m/{name}.patch"
                for name in (
                    "one",
                    "two",
                    "part",
                    "held",
                    "fixed",
                    "local",
                    "bad",
                    "missing",
                )
            ]
            found = upstream.released_tags(api, tmp, names)
        assert found == {
            "patches/m/one.patch": ["v2"],
            "patches/m/two.patch": ["v2", "the BCR"],
            "patches/m/fixed.patch": ["v0.9.0"],
        }

    def test_issues_next_to_a_fix_do_not_decide(self) -> None:
        """Check an issue named next to a pull request neither blocks nor reports."""
        api = FakeGitHub(
            {
                "/repos/o/r/issues/1": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/1": {
                    "merged": True,
                    "merge_commit_sha": "abc",
                    "merged_at": "2026-02-01T00:00:00Z",
                },
                "/repos/o/r/releases?per_page=20": [
                    _release("v2", "2026-03-01T00:00:00Z"),
                ],
                "/repos/o/r/compare/v2...abc": {"status": "behind"},
                "/repos/o/r/issues/8": {"state": "closed"},
                "/repos/o/r/issues/9": {"state": "open"},
            }
        )
        with tempfile.TemporaryDirectory() as tmp:
            _write(
                tmp, "patches/m/fixed.patch", "Upstream: o/r#8, o/r#1, o/r#9\n--- a/x\n"
            )
            _write(tmp, "patches/m/issue.patch", "Upstream: o/r#8\n--- a/x\n")
            _write(tmp, "patches/m/open.patch", "Upstream: o/r#9\n--- a/x\n")
            names = [f"patches/m/{n}.patch" for n in ("fixed", "issue", "open")]
            found = upstream.released_tags(api, tmp, names)
            text = upstream.report(api, str(Path(tmp) / "patches"))
        assert found == {"patches/m/fixed.patch": ["v2"]}
        assert text == (
            "## Upstream fix released: "
            "bump the module and delete the patch or carry\n\n"
            "- `patches/m/fixed.patch`: [o/r#1](https://github.com/o/r/pull/1) "
            "is in v2\n\n"
            "## Upstream ref closed without a merge: find where the fix went\n\n"
            "- `patches/m/issue.patch`: [o/r#8](https://github.com/o/r/pull/8)\n"
        )

    def test_empty_when_nothing_to_do(self) -> None:
        """Check empty when nothing to do."""
        api = FakeGitHub({"/repos/o/r/issues/3": {"state": "open"}})
        with tempfile.TemporaryDirectory() as tmp:
            root = str(Path(tmp) / "patches")
            _write(root, "m/open.patch", "Upstream: o/r#3\n--- a/x\n")
            assert upstream.report(api, root) == ""

    def test_reports_carries(self) -> None:
        """Check reports carries."""
        api = FakeGitHub(
            {
                "/repos/o/r/issues/1": {"state": "closed", "pull_request": {}},
                "/repos/o/r/pulls/1": {
                    "merged": True,
                    "merge_commit_sha": "abc",
                    "merged_at": "2026-02-01T00:00:00Z",
                },
                "/repos/o/r/releases?per_page=20": [
                    {
                        "tag_name": "v2",
                        "draft": False,
                        "prerelease": False,
                        "published_at": "2026-03-01T00:00:00Z",
                    },
                ],
                "/repos/o/r/compare/v2...abc": {"status": "behind"},
                "/repos/o/r/issues/3": {"state": "open", "pull_request": {}},
            }
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = str(Path(tmp) / "patches")
            Path(root).mkdir(parents=True)
            _write(tmp, "cc/x/BUILD.bazel", "x = 1\n    # Upstream: o/r#1\n")
            _write(tmp, "cc/x/defs.bzl", "# Upstream: o/r#3\n")
            _write(tmp, "cc/y/BUILD.bazel", "# Upstream: see docs\n")
            _write(tmp, "cc/z/BUILD.bazel", "# Upstream prebuilt on linux\n")
            _write(tmp, ".git/BUILD.bazel", "# Upstream: o/r#1\n")
            _write(tmp, "cc/x/notes.txt", "# Upstream: o/r#1\n")
            found = upstream.collect(api, root)
        assert found == upstream.Findings(
            released=[
                "- `cc/x/BUILD.bazel`: [o/r#1](https://github.com/o/r/pull/1) is in v2"
            ],
            bad=[
                (
                    "- `cc/y/BUILD.bazel`: not an owner/repo#N ref "
                    "or owner/repo@<40-hex sha>: 'see docs'"
                )
            ],
        )

    def test_reports_closed_consumer_fix_issues(self) -> None:
        """Check reports closed consumer fix issues."""
        api = FakeGitHub(
            {
                "/repos/devhusdk/rules_dx/issues/10": {"state": "open"},
                "/repos/devhusdk/rules_dx/issues/11": {"state": "closed"},
            }
        )
        readme = (
            "- It ends with `Consumer fix: #N` when consumers need the fix too.\n"
            "| Module | Version | Patches | Why |\n"
            "| --- | --- | --- | --- |\n"
            "| `m` | 1.0 | `a.patch` | Fixes a. Consumer fix: #10 |\n"
            "| `m` | 1.0 | `b.patch` | Fixes b. Consumer fix: #11 |\n"
            "| `m` | 1.0 | `c.patch` | Root only. Fixes c |\n"
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = str(Path(tmp) / "patches")
            _write(root, "README.md", readme)
            text = upstream.report(api, root)
        assert (
            text == "## Consumer fix issue closed while the patch is applied: "
            "reclassify as Root only or name an open issue\n\n"
            "- `m` `b.patch`: [#11](https://github.com/devhusdk/rules_dx/issues/11) "
            "is closed\n"
        )
