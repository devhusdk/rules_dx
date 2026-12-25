"""Tests that run the built ansible-lint tool on playbooks."""

import pathlib

import pytest
from ansible_lint_runner import PLAYBOOK, TASKS, VIOLATIONS_FOUND, lint, run_lint

VAULT = """$ANSIBLE_VAULT;1.1;AES256
63663964333362343066633137633261653463366463376535653862316235373264623662663063
6161326634373934666536323237353639356365333066350a336466326164353935316264376362
33363237303961373236383634333962616335356665393930353835633262636262353165623739
6465313566353030620a653763613037323366653032333462303530633965386130373537353761
65616438653062336333623630356661636438643262666335306366356261323234
"""
RECORD_COMMAND = """import pathlib
import sys

if "--ansible-shim" in sys.orig_argv:
    name = sys.orig_argv[sys.orig_argv.index("--ansible-shim") + 1]
    with pathlib.Path({log!r}).open("a", encoding="utf-8") as log:
        log.write(name + "\\n")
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


class TestAnsibleLintRun:
    """Findings of the real tool."""

    def test_only_an_unknown_become_method_is_reported(self) -> None:
        """The schema rule accepts exactly the become methods that ansible-doc lists."""
        code, findings = lint(
            {
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
                "unknown.yml": PLAYBOOK.format(method="unknown"),
            },
            targets=["site.yml", "unknown.yml"],
        )
        assert code == VIOLATIONS_FOUND
        assert [finding[:2] for finding in findings] == [
            ("schema[playbook]", "unknown.yml")
        ]

    @pytest.mark.parametrize(
        ("playbook", "commands"),
        [
            (
                TASKS.format(tasks="    - name: Pause\n      ansible.builtin.pause:"),
                ["ansible-playbook"],
            ),
            (
                PLAYBOOK.format(method="ansible.builtin.sudo"),
                ["ansible-doc", "ansible-playbook"],
            ),
        ],
        ids=["no_become_method", "become_method"],
    )
    def test_only_needed_commands_start(
        self, tmp_path: pathlib.Path, playbook: str, commands: list[str]
    ) -> None:
        """Each start checks the syntax and lists plugins only for a become method."""
        log = tmp_path / "commands"
        (tmp_path / "sitecustomize.py").write_text(
            RECORD_COMMAND.format(log=str(log)), encoding="utf-8"
        )
        assert lint({"site.yml": playbook}, environ={"PYTHONPATH": str(tmp_path)}) == (
            0,
            [],
        )
        assert sorted(log.read_text(encoding="utf-8").split()) == commands

    def test_the_temporary_directory_does_not_change_stderr(self) -> None:
        """A path that Python would warn about when it parses it prints nothing."""
        files = {"site.yml": PLAYBOOK.format(method="ansible.builtin.sudo")}
        plain, warned = (run_lint(files, scratch_name=name) for name in ("tmp", "1if"))
        assert (warned.returncode, warned.stderr) == (0, plain.stderr)

    def test_valid_files_do_not_make_a_rule_raise(self) -> None:
        """Input that Ansible accepts does not end in an internal error."""
        playbooks = {
            f"{name}.yml": TASKS.format(tasks=tasks)
            for name, tasks in VALID_TASKS.items()
        }
        _, findings = lint(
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
        assert lint(
            {"group_vars/all/vault.yml": VAULT}, (), ["group_vars/all/vault.yml"]
        ) == (0, [])

    def test_roles_path_of_ansible_cfg_is_used(self) -> None:
        """A role is found in the directory that ansible.cfg names and in roles/."""
        role = """---
- name: Report readiness
  ansible.builtin.debug:
    msg: ready
"""
        playbook = """---
- name: Report
  hosts: all
  roles:
    - role: local
    - role: shared
"""
        assert lint(
            {
                "ansible.cfg": "[defaults]\nroles_path = shared_roles\n",
                "roles/local/tasks/main.yml": role,
                "shared_roles/shared/tasks/main.yml": role,
                "site.yml": playbook,
            }
        ) == (0, [])

    def test_a_short_module_name_has_its_options_checked(self) -> None:
        """The args rule reports a wrong option of a module without its collection."""
        tasks = """    - name: Make a file
      tempfile:
        state: unknown"""
        _, findings = lint(
            {
                "site.yml": TASKS.format(tasks=tasks),
                "lint.yml": "skip_list: [fqcn]\n",
            },
            ["-c", "lint.yml"],
        )
        assert [finding[:2] for finding in findings] == [("args[module]", "site.yml")]
