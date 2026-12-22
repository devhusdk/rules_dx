"""Tests that run the built ansible-lint tool on playbooks."""

import json
import os
import pathlib
import subprocess
import tempfile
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
RAISING_RULE = """from ansiblelint.rules import AnsibleLintRule


class RaisingRule(AnsibleLintRule):
    id = "raising"
    description = "Raises on every file."
    tags = ["core"]

    def {method}(self, file):
        raise KeyError("{method} broke")
"""


class TestAnsibleLintRun:
    """Findings of the real tool."""

    def lint(
        self, files: Mapping[str, str], args: Sequence[str] = ()
    ) -> tuple[int, list[tuple[str, str, str]]]:
        """Lint site.yml among files and return the exit code and (rule, path, text) findings."""
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                path = pathlib.Path(root, name)
                path.parent.mkdir(exist_ok=True)
                path.write_text(text, encoding="utf-8")
            scratch = pathlib.Path(root, "scratch")
            scratch.mkdir()
            tool = pathlib.Path(os.environ["TEST_SRCDIR"], os.environ["ANSIBLE_LINT"])
            run = subprocess.run(
                [
                    tool,
                    "--offline",
                    "--nocolor",
                    "-f",
                    "sarif",
                    "--project-dir",
                    root,
                    *args,
                    "site.yml",
                ],
                cwd=root,
                env={
                    **os.environ,
                    "HOME": str(scratch),
                    "RUNFILES_DIR": os.environ["TEST_SRCDIR"],
                    "TMPDIR": str(scratch),
                },
                capture_output=True,
                check=False,
                encoding="utf-8",
            )
        assert run.stdout, run.stderr
        return run.returncode, [
            (
                result["ruleId"],
                result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
                result["message"]["text"],
            )
            for result in json.loads(run.stdout)["runs"][0]["results"]
        ]

    def test_an_available_become_method_passes(self) -> None:
        """The schema rule accepts a become method that ansible-doc lists."""
        assert self.lint(
            {"site.yml": PLAYBOOK.format(method="ansible.builtin.sudo")}
        ) == (0, [])

    def test_an_unknown_become_method_is_reported(self) -> None:
        """The schema rule reports a become method that ansible-doc does not list."""
        code, findings = self.lint({"site.yml": PLAYBOOK.format(method="unknown")})
        assert code == VIOLATIONS_FOUND
        assert [finding[:2] for finding in findings] == [
            ("schema[playbook]", "site.yml")
        ]

    def test_a_rule_that_raises_is_reported(self) -> None:
        """An exception in any match method of a rule becomes a finding on the file."""
        for method in ("matchlines", "matchtasks", "matchyaml"):
            code, findings = self.lint(
                {
                    "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
                    "rules/raising.py": RAISING_RULE.format(method=method),
                },
                ["-R", "-r", "rules"],
            )
            assert code == VIOLATIONS_FOUND, method
            assert [finding[:2] for finding in findings] == [
                ("internal-error", "site.yml")
            ], method
            assert f"{method} broke" in findings[0][2]

    def test_selected_tags_do_not_hide_a_rule_that_raises(self) -> None:
        """A config that selects only the raising rule still reports its error."""
        code, findings = self.lint(
            {
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
                "rules/raising.py": RAISING_RULE.format(method="matchyaml"),
                "lint.yml": "tags: [raising]\n",
            },
            ["-R", "-r", "rules", "-c", "lint.yml"],
        )
        assert code == VIOLATIONS_FOUND
        assert [finding[:2] for finding in findings] == [("internal-error", "site.yml")]
