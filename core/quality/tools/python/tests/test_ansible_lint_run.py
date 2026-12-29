"""Tests that run the built ansible-lint tool on playbooks."""

import os
import pathlib
import tempfile

import pytest
from ansible_lint_runner import (
    PLAYBOOK,
    TASKS,
    VIOLATIONS_FOUND,
    lint,
    read_findings,
    run_in,
    run_lint,
    write_files,
)

INVALID_CONFIG = 3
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
LOWER_CASE_COMMAND = TASKS.format(
    tasks="    - name: report\n      ansible.builtin.command: echo ready"
)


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
    - role: other
    - role: shared
"""
        assert lint(
            {
                "ansible.cfg": "[defaults]\nroles_path = other_roles:shared_roles\n",
                "other_roles/other/tasks/main.yml": role,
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

    def test_a_syntax_error_is_reported_on_its_file(self) -> None:
        """What `ansible-playbook` rejects is a finding on the file it names."""
        broken = "---\n- name: Report\n  no_such_action_or_module:\n"
        code, findings = lint(
            {
                "all.yml": (
                    "---\n- name: Import\n  ansible.builtin.import_playbook: web.yml\n"
                ),
                "roles/wéb/tasks/main.yml": broken,
                "site.yml": TASKS.format(tasks="    - name: Report\n      vars: 1"),
                "web.yml": "---\n- name: Web\n  hosts: all\n  roles:\n    - wéb\n",
            },
            targets=["site.yml", "all.yml", "roles/wéb"],
        )
        assert code == VIOLATIONS_FOUND
        assert sorted(finding[:2] for finding in findings) == [
            ("role-name", "roles/wéb"),
            ("syntax-check[specific]", "site.yml"),
            ("syntax-check[unknown-module]", "roles/wéb/tasks/main.yml"),
        ]

    def test_collections_of_two_roots_are_used(self) -> None:
        """Modules and roles are found in every directory of the collections path."""
        own_playbook = "b/ansible_collections/second/tools/playbooks/site.yml"
        module = """from ansible.module_utils.basic import AnsibleModule
from ansible_collections.second.tools.plugins.module_utils.spec import SPEC


def main():
    AnsibleModule(argument_spec=SPEC).exit_json()


if __name__ == "__main__":
    main()
"""
        role = (
            "---\n- name: Report readiness\n  ansible.builtin.debug:\n    msg: ready\n"
        )
        playbook = """---
- name: Report
  hosts: all
  roles:
    - role: first.tools.web
  tasks:
    - name: Use a module
      second.tools.count:
        size: 1
"""
        files = {
            "a/ansible_collections/first/tools/roles/web/tasks/main.yml": role,
            "b/ansible_collections/second/tools/plugins/modules/count.py": module,
            "b/ansible_collections/second/tools/plugins/module_utils/spec.py": (
                'SPEC = {"count": {"type": "int"}}\n'
            ),
            own_playbook: TASKS.format(
                tasks="    - name: Use a module\n      count:\n        count: 1"
            ),
            "lint.yml": "skip_list: [fqcn]\n",
            "site.yml": playbook,
        }
        with tempfile.TemporaryDirectory() as root:
            write_files(root, files)
            roots = [str(pathlib.Path(root, name).resolve()) for name in ("a", "b")]
            flags = ["--dx-collections-path", os.pathsep.join(roots), "-c", "lint.yml"]
            run = run_in(root, flags, ["site.yml", own_playbook])
        _code, findings = read_findings(run)
        assert [finding[:2] for finding in findings] == [("args[module]", "site.yml")]

    def test_a_fix_keeps_the_line_endings(self) -> None:
        """A fixed file has the wanted keys order and LF line endings."""
        task = """    - ansible.builtin.debug:
        msg: "réady"
      name: Report readiness"""
        fixed = """    - name: Report readiness
      ansible.builtin.debug:
        msg: "réady\""""
        with tempfile.TemporaryDirectory() as root:
            write_files(root, {"site.yml": TASKS.format(tasks=task)})
            run = run_in(root, ["--fix=yaml,key-order,jinja"])
            text = pathlib.Path(root, "site.yml").read_bytes().decode()
        assert text == TASKS.format(tasks=fixed), run.stderr

    @pytest.mark.parametrize("playbook", ["site.yml", "playbooks/site.yml"])
    @pytest.mark.parametrize(
        ("config", "code", "rules"),
        [
            ("profile: production\n", 0, []),
            (
                "strict: true\n",
                VIOLATIONS_FOUND,
                ["name[casing]"],
            ),
        ],
        ids=["default", "strict"],
    )
    def test_an_ignored_finding_shows_only_when_it_fails(
        self, playbook: str, config: str, code: int, rules: list[str]
    ) -> None:
        """An entry with `skip` always hides, and one without only if not strict."""
        found, findings = lint(
            {
                ".ansible-lint-ignore": (
                    f"{playbook} name[casing]\n{playbook} no-changed-when skip\n"
                ),
                "lint.yml": config,
                playbook: LOWER_CASE_COMMAND,
            },
            ["-c", "lint.yml"],
            targets=[playbook],
        )
        assert (found, [finding[0] for finding in findings]) == (code, rules)

    @pytest.mark.parametrize("config", ["write_list: [all]\n", "profile: min\n"])
    def test_the_config_does_not_choose_the_fixes(self, config: str) -> None:
        """Only the rules that `--fix` names change a file, in every profile."""
        files = {"lint.yml": config, "site.yml": LOWER_CASE_COMMAND}
        for flags in ([], ["--fix=yaml,key-order,jinja"]):
            with tempfile.TemporaryDirectory() as root:
                write_files(root, files)
                run = run_in(root, ["-c", "lint.yml", *flags])
                text = pathlib.Path(root, "site.yml").read_text(encoding="utf-8")
            assert run.returncode in {0, VIOLATIONS_FOUND}, run.stderr
            assert text == LOWER_CASE_COMMAND

    @pytest.mark.parametrize(
        ("config", "message"),
        [
            (
                "skip_list: [name\n",
                (
                    "lint/config.yml:2:1: invalid YAML: while parsing a flow sequence: "
                    "did not find expected ',' or ']'"
                ),
            ),
            (
                "profile: min\n---\nprofile: basic\n",
                (
                    "lint/config.yml:2:1: invalid YAML: expected a single document in the "
                    "stream: but found another document"
                ),
            ),
            (
                "# é\nprofile: !unknown min\n",
                (
                    "lint/config.yml:2:10: invalid YAML: "
                    "could not determine a constructor for the tag '!unknown'"
                ),
            ),
            (
                "# é\nprofile: \x01min\n",
                (
                    "lint/config.yml:2:10: invalid YAML: "
                    "control characters are not allowed"
                ),
            ),
            (
                "unknown: 1\n",
                (
                    "Invalid configuration file lint/config.yml. $ Additional properties "
                    "are not allowed ('unknown' was unexpected). "
                    "See https://docs.ansible.com/projects/lint/configuring/"
                ),
            ),
        ],
        ids=["syntax", "documents", "tag", "character", "key"],
    )
    def test_a_broken_config_is_named_in_one_line(
        self, config: str, message: str
    ) -> None:
        """The only output is the project's path of the config and what is wrong."""
        run = run_lint(
            {
                "lint/config.yml": config,
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
            },
            ["-c", "lint/config.yml"],
        )
        assert (run.returncode, run.stdout) == (INVALID_CONFIG, ""), run.stderr
        (line,) = run.stderr.splitlines()
        assert message in line
        assert str(pathlib.Path(tempfile.gettempdir())) not in line

    @pytest.mark.parametrize(
        "name", [".ansible-lint-ignore", ".config/ansible-lint-ignore.txt"]
    )
    def test_an_ignore_line_without_a_rule_is_named_in_one_line(
        self, name: str
    ) -> None:
        """The only output is the place in the ignore file and what is missing."""
        run = run_lint(
            {
                name: (
                    "# Known findings\n\nsite.yml name[casing] skip\n"
                    "roles/[web]/main.yml # later\nsite.yml\n"
                ),
                "site.yml": LOWER_CASE_COMMAND,
            }
        )
        assert (run.returncode, run.stdout) == (INVALID_CONFIG, ""), run.stderr
        (line,) = run.stderr.splitlines()
        assert (
            f"{name}:4: a rule is missing after the path 'roles/[web]/main.yml'" in line
        )

    def test_comments_and_empty_lines_of_the_ignore_file_are_skipped(self) -> None:
        """Entries around them, with and without a qualifier, still apply."""
        code, findings = lint(
            {
                ".config/ansible-lint-ignore.txt": (
                    "# Known findings\n\n  # indented\n"
                    "site.yml name[casing] # later\nsite.yml no-changed-when skip\n"
                ),
                "site.yml": LOWER_CASE_COMMAND,
            }
        )
        assert (code, findings) == (0, [])

    def test_another_error_of_the_config_shows_in_full(self) -> None:
        """An exception that is no YAML error keeps its traceback."""
        run = run_lint(
            {
                "lint.yml": "skip_list: [2026-01-01]\n",
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
            },
            ["-c", "lint.yml"],
        )
        assert run.returncode not in {0, VIOLATIONS_FOUND, INVALID_CONFIG}
        assert "Traceback" in run.stderr
        assert "TypeError" in run.stderr

    def test_invalid_yaml_in_a_playbook_is_a_finding(self) -> None:
        """A playbook that is not YAML is reported on its file."""
        code, findings = lint({"site.yml": "---\n- name: [Report\n"})
        assert code == VIOLATIONS_FOUND
        assert {path for _, path, _ in findings} == {"site.yml"}
