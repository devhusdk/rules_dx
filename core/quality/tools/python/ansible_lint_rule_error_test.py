"""Tests that run the built ansible-lint tool with a rule that raises."""

from collections.abc import Mapping

from ansible_lint_runner import PLAYBOOK, TASKS, VIOLATIONS_FOUND, lint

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
    id = "raising-{method}"
    description = "Raises on every file."
    tags = ["core"]

    def {method}(self, file):
        raise KeyError("{method} broke")
"""


class TestAnsibleLintRuleError:
    """Findings of the real tool for a rule that raises."""

    def test_a_rule_that_raises_is_reported(self) -> None:
        """An exception in any match method of a rule becomes a finding on the file."""
        methods = ("matchlines", "matchtasks", "matchyaml")
        code, findings = lint(
            {
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
                **{
                    f"rules/{method}.py": RAISING_RULE.format(method=method)
                    for method in methods
                },
            },
            ["-R", "-r", "rules"],
        )
        assert code == VIOLATIONS_FOUND
        assert [finding[:2] for finding in findings] == [
            ("internal-error", "site.yml")
        ] * len(methods)
        for method in methods:
            assert sum(f"{method} broke" in text for _, _, text in findings) == 1

    def test_selected_tags_do_not_hide_a_rule_that_raises(self) -> None:
        """A config that selects only the raising rule still reports its error."""
        code, findings = lint(
            {
                "site.yml": PLAYBOOK.format(method="ansible.builtin.sudo"),
                "rules/raising.py": RAISING_RULE.format(method="matchyaml"),
                "lint.yml": "tags: [raising-matchyaml]\n",
            },
            ["-R", "-r", "rules", "-c", "lint.yml"],
        )
        assert code == VIOLATIONS_FOUND
        assert [finding[:2] for finding in findings] == [("internal-error", "site.yml")]

    def lint_two_tasks(
        self, config: str, playbooks: Mapping[str, str]
    ) -> tuple[int, list[tuple[str, str, str]]]:
        """Lint playbooks with a rule that raises on the task named First."""
        return lint(
            {**playbooks, "rules/raising.py": RAISING_TASK_RULE, "lint.yml": config},
            ["-R", "-r", "rules", "-c", "lint.yml"],
            list(playbooks),
        )

    def test_a_rule_that_raises_names_the_task_and_goes_on(self) -> None:
        """The finding names the task, and an exclusion or a noqa comment hides it.

        The rule still checks the next task in every file.
        """
        code, findings = self.lint_two_tasks(
            'exclude_paths: [excluded.yml, "g*.yml", other/]\n',
            {
                "excluded.yml": TWO_TASKS,
                "globbed.yml": TWO_TASKS,
                "noqa.yml": TWO_TASKS.replace("First", "First # noqa: internal-error"),
                "site.yml": TWO_TASKS,
            },
        )
        assert code == VIOLATIONS_FOUND
        assert sorted(finding[:2] for finding in findings) == [
            ("internal-error", "site.yml"),
            ("raising", "excluded.yml"),
            ("raising", "globbed.yml"),
            ("raising", "noqa.yml"),
            ("raising", "site.yml"),
        ]
        assert [text for rule, _, text in findings if rule == "internal-error"] == [
            "Rule raising could not check task \"First\": KeyError: 'broke'"
        ]

    def test_config_applies_to_a_rule_that_raises(self) -> None:
        """A warning and a skip work as for other rules."""
        both = ["internal-error", "raising"]
        for config, code, rules in (
            ("skip_list: [internal-error]\n", VIOLATIONS_FOUND, ["raising"]),
            ("warn_list: [raising]\n", VIOLATIONS_FOUND, both),
            ("warn_list: [internal-error, raising]\n", 0, both),
        ):
            result = self.lint_two_tasks(config, {"site.yml": TWO_TASKS})
            assert (result[0], [finding[0] for finding in result[1]]) == (
                code,
                rules,
            ), config
