"""Covers the fail-closed behavior of the FORD driver."""

import pathlib
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parents[1]))

import ford_dump


def test_a_source_ford_cannot_read_fails_the_dump(tmp_path: pathlib.Path) -> None:
    """Name the file instead of leaving its modules out."""
    (tmp_path / "good.f90").write_text(
        "module good\nend module good\n", encoding="utf-8"
    )
    (tmp_path / "bad.f90").write_bytes(b"! caf\xe9\nmodule bad\nend module bad\n")
    out = tmp_path / "out.json"
    ran = subprocess.run(
        [
            sys.executable,
            ford_dump.__file__,
            "--root",
            str(tmp_path),
            "--out",
            str(out),
        ],
        capture_output=True,
        check=False,
        text=True,
    )
    assert ran.returncode != 0
    assert "cannot read bad.f90;" in ran.stderr
    assert not out.exists()
