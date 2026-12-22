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
TASKS = """---
- name: Report
  hosts: all
  tasks:
{tasks}
"""
VAULT = """$ANSIBLE_VAULT;1.1;AES256
63663964333362343066633137633261653463366463376535653862316235373264623662663063
6161326634373934666536323237353639356365333066350a336466326164353935316264376362
33363237303961373236383634333962616335356665393930353835633262636262353165623739
6465313566353030620a653763613037323366653032333462303530633965386130373537353761
65616438653062336333623630356661636438643262666335306366356261323234
"""
VALID_TASKS = {
    "no_tasks": "  post_tasks:",
    "empty_task": "    -",
    "empty_keywords": """    - name: Report readiness
      ansible.builtin.debug:
        msg: ready
      vars:
      when:""",
    "set_fact": """    - name: Set a fact
      set_fact:
        ready: true""",
    "setup": """    - name: Read the facts
      setup:
        gather_subset: min""",
    "tempfile": """    - name: Make a file
      tempfile:
        state: file""",
    "library_of_the_managed_host": """    - name: Use a local module
      needs_library:""",
    "module_that_runs_on_import": """    - name: Use a local module
      runs_on_import:
        count: "{{ ansible_facts.processor_count }}\"""",
}
LIBRARY = {
    "library/needs_library.py": """import dx_library_of_the_managed_host
from ansible.module_utils.basic import AnsibleModule


def main():
    AnsibleModule(argument_spec={}).exit_json()


if __name__ == "__main__":
    main()
""",
    "library/runs_on_import.py": """from ansible.module_utils.basic import AnsibleModule

AnsibleModule(argument_spec={"count": {"type": "int"}}).exit_json()
""",
}
VALID_ROLES = {
    "roles.yml": """---
- name: Report
  hosts: all
  roles:
    - name: web
      vars:
  post_tasks:
""",
    "roles/web/meta/main.yml": """---
dependencies:
  - name: db
  - src: https://example.com/roles/cache.git
""",
    "roles/web/tasks/main.yml": "---\n",
    "roles/cache/tasks/main.yml": "---\n",
    "roles/db/meta/main.yml": "---\ndependencies:\n",
    "roles/db/tasks/main.yml": "---\n",
}
RAISING_TASK_RULE = """from ansiblelint.rules import AnsibleLintRule


class RaisingRule(AnsibleLintRule):
    id = "raising"
    description = "Raises on one task and reports another."
    tags = ["core"]

    def matchtask(self, task, file=None):
        if task["name"] == "First":
            raise KeyError("broke")
        return task["name"] == "Second"
"""
TWO_TASKS = TASKS.format(
    tasks="""    - name: First
      ansible.builtin.debug:
        msg: one
    - name: Second
      ansible.builtin.debug:
        msg: two"""
)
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
        self,
        files: Mapping[str, str],
        args: Sequence[str] = (),
        targets: Sequence[str] = ("site.yml",),
    ) -> tuple[int, list[tuple[str, str, str]]]:
        """Lint targets among files and return the exit code and (rule, path, text) findings."""
        with tempfile.TemporaryDirectory() as root:
            for name, text in files.items():
                path = pathlib.Path(root, name)
                path.parent.mkdir(parents=True, exist_ok=True)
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
                    *targets,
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

    def lint_two_tasks(
        self, config: str, playbook: str = TWO_TASKS
    ) -> tuple[int, list[tuple[str, str, str]]]:
        """Lint two tasks with a rule that raises on the first one."""
        return self.lint(
            {
                "site.yml": playbook,
                "rules/raising.py": RAISING_TASK_RULE,
                "lint.yml": config,
            },
            ["-R", "-r", "rules", "-c", "lint.yml"],
        )

    def test_a_rule_that_raises_names_the_task_and_goes_on(self) -> None:
        """The finding names the task, and the rule still checks the next one."""
        code, findings = self.lint_two_tasks("strict: false\n")
        assert code == VIOLATIONS_FOUND
        assert [finding[0] for finding in findings] == ["internal-error", "raising"]
        assert (
            "Rule raising could not check task \"First\": KeyError: 'broke'"
            in findings[0][2]
        )

    def test_config_applies_to_a_rule_that_raises(self) -> None:
        """An exclusion, a warning, a skip and a noqa comment work as for other rules."""
        both = ["internal-error", "raising"]
        for config, code, rules in (
            ("exclude_paths: [site.yml]\n", VIOLATIONS_FOUND, ["raising"]),
            ('exclude_paths: ["s*.yml"]\n', VIOLATIONS_FOUND, ["raising"]),
            ("exclude_paths: [other/]\n", VIOLATIONS_FOUND, both),
            ("skip_list: [internal-error]\n", VIOLATIONS_FOUND, ["raising"]),
            ("warn_list: [raising]\n", VIOLATIONS_FOUND, both),
            ("warn_list: [internal-error, raising]\n", 0, both),
        ):
            result = self.lint_two_tasks(config)
            assert (result[0], [finding[0] for finding in result[1]]) == (
                code,
                rules,
            ), config
        _, findings = self.lint_two_tasks(
            "strict: false\n",
            TWO_TASKS.replace("First", "First # noqa: internal-error"),
        )
        assert [finding[0] for finding in findings] == ["raising"]

    def test_valid_files_do_not_make_a_rule_raise(self) -> None:
        """Input that Ansible accepts does not end in an internal error."""
        playbooks = {
            f"{name}.yml": TASKS.format(tasks=tasks)
            for name, tasks in VALID_TASKS.items()
        }
        _, findings = self.lint(
            {
                **playbooks,
                **LIBRARY,
                **VALID_ROLES,
                "lint.yml": "skip_list: [fqcn, schema]\n",
            },
            ["-c", "lint.yml"],
            [*playbooks, *VALID_ROLES],
        )
        assert findings == []

    def test_a_vault_file_passes(self) -> None:
        """A vars file that is encrypted as a whole has nothing to check."""
        assert self.lint(
            {"group_vars/all/vault.yml": VAULT}, (), ["group_vars/all/vault.yml"]
        ) == (0, [])

    def test_a_short_module_name_has_its_options_checked(self) -> None:
        """The args rule reports a wrong option of a module without its collection."""
        tasks = """    - name: Make a file
      tempfile:
        state: unknown"""
        _, findings = self.lint(
            {
                "site.yml": TASKS.format(tasks=tasks),
                "lint.yml": "skip_list: [fqcn]\n",
            },
            ["-c", "lint.yml"],
        )
        assert [finding[:2] for finding in findings] == [("args[module]", "site.yml")]
