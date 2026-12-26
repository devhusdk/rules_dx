"""Tests which files of a test run reach the evidence directory."""

import shutil
from pathlib import Path

import collect_test_logs
import pytest
from link_directory import link_directory

RUN = (
    "a/one/test.log",
    "a/one/test.xml",
    "a/one/test.outputs/test.log",
    "a/one/test.outputs/a name \u00e9.txt",
    "b/two/shard_1_of_2/test.log",
    "b/two/shard_1_of_2/coverage.dat",
)


@pytest.fixture(name="logs")
def fixture_logs(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """Runs each test in a workspace whose test logs are still empty."""
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("RUNNER_TEMP", str(tmp_path / "temp"))
    logs = tmp_path / "bazel-testlogs"
    logs.mkdir()
    return logs


def write(root: Path, *names: str) -> None:
    """Writes files that hold their own name."""
    for name in names:
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(name, encoding="utf-8")


def copied(root: Path) -> dict[str, str]:
    """Reads every file that reached the evidence directory."""
    target = root / "temp" / "evidence" / "testlogs"
    return {
        path.relative_to(target).as_posix(): path.read_text(encoding="utf-8")
        for path in target.rglob("*")
        if path.is_file()
    }


class TestCollectTestLogs:
    """What is copied and what is passed over."""

    def test_copies_logs_with_their_outputs(self, logs: Path, tmp_path: Path) -> None:
        """Checks that only files of a test are copied."""
        write(logs, *RUN, "a/one/extra", "c/test.xml", "c/test.outputs/x")
        assert collect_test_logs.main() == 0
        assert copied(tmp_path) == {name: name for name in RUN}

    def test_follows_links_but_no_loops(self, logs: Path, tmp_path: Path) -> None:
        """Checks that a link is followed once and a dead one is passed over."""
        write(logs, "a/test.log", "a/test.outputs/x", "b/test.log")
        write(tmp_path / "elsewhere", "deep/y")
        outputs = logs / "a" / "test.outputs"
        (tmp_path / "gone").mkdir()
        link_directory(outputs / "dead", tmp_path / "gone")
        shutil.rmtree(tmp_path / "gone")
        link_directory(outputs / "linked", tmp_path / "elsewhere")
        link_directory(outputs / "loop", logs / "a")
        link_directory(tmp_path / "elsewhere" / "deep" / "up", tmp_path / "elsewhere")
        assert collect_test_logs.main() == 0
        assert copied(tmp_path) == {
            "a/test.log": "a/test.log",
            "a/test.outputs/x": "a/test.outputs/x",
            "a/test.outputs/linked/deep/y": "deep/y",
            "b/test.log": "b/test.log",
        }

    def test_accepts_a_workspace_without_test_logs(
        self, logs: Path, tmp_path: Path
    ) -> None:
        """Checks that a run without tests is no failure."""
        logs.rmdir()
        assert collect_test_logs.main() == 0
        assert copied(tmp_path) == {}
