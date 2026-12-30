"""The pytest runner reads no configuration from above the runfiles tree."""

import os
import subprocess
import sys
from pathlib import Path

import pytest

_REJECTED_ABOVE = (
    '[tool.pytest.ini_options]\naddopts = "--dx-config-above-the-runfiles"\n'
)
_CHECK_PREFIX = "[pytest]\npython_functions = check_*\n"


@pytest.mark.parametrize(
    ("configs", "test_name"),
    [
        ({"pyproject.toml": _REJECTED_ABOVE}, "test_inner"),
        (
            {
                "pyproject.toml": _REJECTED_ABOVE,
                "tree.runfiles/_main/pytest.ini": _CHECK_PREFIX,
            },
            "check_inner",
        ),
    ],
    ids=["ignores_the_config_above", "applies_the_config_inside"],
)
def test_pytest_reads_only_the_runfiles(
    tmp_path: Path, configs: dict[str, str], test_name: str
) -> None:
    """A config above the tree is ignored, one inside it applies."""
    runfiles = tmp_path / "tree.runfiles" / "_main"
    files = configs | {
        "tree.runfiles/_main/pkg/test_inner.py": f"def {test_name}():\n    pass\n",
        "tree.runfiles/_main/pkg/inner.pytest_paths": "pkg/test_inner.py\n",
    }
    for relative, content in files.items():
        path = tmp_path / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    env = {
        key: value
        for key, value in os.environ.items()
        if key == "TEST_TMPDIR"
        or not key.startswith(("TEST", "COVERAGE", "XML_OUTPUT_FILE"))
    }
    env |= {"BAZEL_TARGET": "//pkg:inner", "BAZEL_TARGET_NAME": "inner"}
    launcher = sys.modules["__main__"].__file__
    assert launcher is not None

    result = subprocess.run(
        [sys.executable, str(Path(launcher).absolute())],
        cwd=runfiles,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert f"{test_name} PASSED" in result.stdout
