"""Coverage records workspace sources only, not files of the interpreter that share their name."""

import os
import subprocess
import sys
from pathlib import Path


def test_a_standard_library_file_is_not_credited_to_a_workspace_source(
    tmp_path: Path,
) -> None:
    """Run a script that enters argparse while the manifest lists argparse.py and tool.py."""
    (tmp_path / "tool.py").write_text("def run():\n    return 1\n", encoding="utf-8")
    script = tmp_path / "main.py"
    script.write_text(
        "import argparse\nimport tool\nargparse.ArgumentParser()\ntool.run()\n",
        encoding="utf-8",
    )
    manifest = tmp_path / "manifest.txt"
    manifest.write_text("argparse.py\ntool.py\n", encoding="utf-8")
    reports = tmp_path / "reports"
    reports.mkdir()
    env = dict(os.environ)
    env.update(
        COVERAGE_MANIFEST=str(manifest),
        COVERAGE_DIR=str(reports),
        PYTHONPATH=os.pathsep.join(path for path in sys.path if path),
    )
    subprocess.run([sys.executable, str(script)], check=True, env=env)
    records = "".join(path.read_text(encoding="utf-8") for path in reports.iterdir())
    covered = [line for line in records.splitlines() if line.startswith("SF:")]
    assert covered == ["SF:tool.py"]
