"""Runs the built ansible-lint tool on files a test writes."""

import json
import os
import pathlib
import subprocess
import tempfile
import types
from collections.abc import Mapping, Sequence

VIOLATIONS_FOUND = 2
PLAYBOOK = """---
- name: Report
  hosts: all
  become: true
  become_method: {method}
  tasks:
    - name: Report readiness
      ansible.builtin.debug:
        msg: ready
"""
TASKS = """---
- name: Report
  hosts: all
  tasks:
{tasks}
"""


def write_files(root: str, files: Mapping[str, str]) -> None:
    """Write files below root."""
    for name, text in files.items():
        path = pathlib.Path(root, name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def run_in(
    root: str,
    args: Sequence[str] = (),
    targets: Sequence[str] = ("site.yml",),
    environ: Mapping[str, str] = types.MappingProxyType({}),
    scratch_name: str = "scratch",
) -> subprocess.CompletedProcess[str]:
    """Lint targets below root with a temporary directory of the given name."""
    scratch = pathlib.Path(root, scratch_name)
    scratch.mkdir()
    tool = pathlib.Path(os.environ["TEST_SRCDIR"], os.environ["ANSIBLE_LINT"])
    return subprocess.run(
        [
            tool,
            *args,
            "--offline",
            "--nocolor",
            "-f",
            "sarif",
            "--project-dir",
            root,
            *targets,
        ],
        cwd=root,
        env={
            **os.environ,
            "HOME": str(scratch),
            "PYTHONWARNINGS": "",
            "RUNFILES_DIR": os.environ["TEST_SRCDIR"],
            "TMPDIR": str(scratch),
            **environ,
        },
        capture_output=True,
        check=False,
        encoding="utf-8",
    )


def run_lint(
    files: Mapping[str, str],
    args: Sequence[str] = (),
    targets: Sequence[str] = ("site.yml",),
    environ: Mapping[str, str] = types.MappingProxyType({}),
    scratch_name: str = "scratch",
) -> subprocess.CompletedProcess[str]:
    """Lint targets among files in a directory of their own."""
    with tempfile.TemporaryDirectory() as root:
        write_files(root, files)
        return run_in(root, args, targets, environ, scratch_name)


def read_findings(
    run: subprocess.CompletedProcess[str],
) -> tuple[int, list[tuple[str, str, str]]]:
    """Return the exit code and the (rule, path, text) findings of a run."""
    if not run.stdout:
        raise RuntimeError(run.stderr)
    return run.returncode, [
        (
            result["ruleId"],
            result["locations"][0]["physicalLocation"]["artifactLocation"][
                "uri"
            ].replace("\\", "/"),
            result["message"]["text"],
        )
        for result in json.loads(run.stdout)["runs"][0]["results"]
    ]


def lint(
    files: Mapping[str, str],
    args: Sequence[str] = (),
    targets: Sequence[str] = ("site.yml",),
    environ: Mapping[str, str] = types.MappingProxyType({}),
) -> tuple[int, list[tuple[str, str, str]]]:
    """Lint targets among files and return the exit code and (rule, path, text) findings."""
    return read_findings(run_lint(files, args, targets, environ))
