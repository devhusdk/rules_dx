"""Tests that a log without read permission fails the copy of the logs."""

import ctypes
import sys
from collections.abc import Iterator
from pathlib import Path

import collect_test_logs
import pytest

CAPABILITY_VERSION_3 = 0x20080522
CAP_DAC_OVERRIDE = 1
CAP_DAC_READ_SEARCH = 2


@pytest.fixture(name="obey_permissions", autouse=True)
def fixture_obey_permissions() -> Iterator[None]:
    """Makes root obey file permissions during a test, as every other user does."""
    if sys.platform != "linux":
        yield
        return
    libc = ctypes.CDLL(None, use_errno=True)
    header = (ctypes.c_uint32 * 2)(CAPABILITY_VERSION_3, 0)
    sets = (ctypes.c_uint32 * 6)()
    assert libc.capget(header, sets) == 0
    effective = sets[0]
    sets[0] = effective & ~(1 << CAP_DAC_OVERRIDE | 1 << CAP_DAC_READ_SEARCH)
    assert libc.capset(header, sets) == 0
    yield
    sets[0] = effective
    assert libc.capset(header, sets) == 0


@pytest.fixture(name="logs")
def fixture_logs(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[Path]:
    """Gives three test logs and makes every directory readable again at the end."""
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("RUNNER_TEMP", str(tmp_path / "temp"))
    logs = tmp_path / "bazel-testlogs"
    for name in ("a", "b", "c"):
        outputs = logs / name / "test.outputs"
        outputs.mkdir(parents=True)
        (logs / name / "test.log").write_text(name, encoding="utf-8")
        (outputs / "x").write_text(name, encoding="utf-8")
    private = tmp_path / "private"
    private.mkdir()
    (private / "x").write_text("x", encoding="utf-8")
    yield logs
    for path in (private, logs / "b", logs / "b" / "test.outputs"):
        path.chmod(0o755)


def assert_denied(denied: Path) -> None:
    """Checks that the user of this test cannot read a path, as root could."""
    with pytest.raises(PermissionError):
        denied.read_bytes()


class TestDenied:
    """The step fails, names the path and still copies the other logs."""

    @pytest.mark.parametrize(
        ("closed", "mode", "named"),
        [
            ("b/test.log", 0o000, "b/test.log"),
            ("b", 0o000, "b"),
            ("b", 0o444, "b/test.log"),
            ("b/test.outputs", 0o444, "b/test.outputs/x"),
        ],
    )
    def test_closed_path(
        self,
        logs: Path,
        capsys: pytest.CaptureFixture[str],
        closed: str,
        mode: int,
        named: str,
    ) -> None:
        """Checks a log, a test directory and an output directory."""
        (logs / closed).chmod(mode)
        assert_denied(
            logs / "b/test.outputs/x" if closed != "b/test.log" else logs / closed
        )
        self.check(logs, capsys, named)

    def test_link_into_a_closed_directory(
        self, logs: Path, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """Checks that a target nobody may look up is not taken for a missing one."""
        link = logs / "b" / "test.outputs" / "link"
        link.symlink_to(tmp_path / "private" / "x")
        (tmp_path / "private").chmod(0o000)
        assert_denied(link)
        self.check(logs, capsys, "b/test.outputs/link")

    def test_link_to_itself(self, logs: Path) -> None:
        """Checks that a link to itself is passed over."""
        link = logs / "b" / "test.outputs" / "self"
        link.symlink_to(link)
        assert collect_test_logs.main() == 0

    @staticmethod
    def check(logs: Path, capsys: pytest.CaptureFixture[str], named: str) -> None:
        """Runs the copy and checks its result."""
        assert collect_test_logs.main() == 1
        assert f"cannot copy bazel-testlogs/{named}: " in capsys.readouterr().err
        target = logs.parent / "temp" / "evidence" / "testlogs"
        for name in ("a", "c"):
            assert (target / name / "test.log").read_text(encoding="utf-8") == name
            assert (target / name / "test.outputs" / "x").is_file()
