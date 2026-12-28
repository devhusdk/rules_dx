"""ansible-lint entry point with ansible-* shims on PATH."""

import contextlib
import copy
import importlib
import inspect
import logging
import os
import pathlib
import shlex
import subprocess
import sys
import tempfile
import types
from collections.abc import Callable, Iterator, MutableMapping, Sequence

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

import ansible_windows
from tool_bootstrap import Dynamic, import_module, site_packages

COLLECTIONS_FLAG = "--dx-collections-path"
COLLECTIONS_ARGS = 2
USAGE_ERROR = 2
SHIM_MODULES = {
    "ansible": "ansible.cli.adhoc",
    "ansible-config": "ansible.cli.config",
    "ansible-doc": "ansible.cli.doc",
    "ansible-galaxy": "ansible.cli.galaxy",
    "ansible-playbook": "ansible.cli.playbook",
}
SHIM_MODE = 0o755
IS_WINDOWS = os.name == "nt"
SCRIPT = str(pathlib.Path(__file__).absolute())
Crash = tuple[Dynamic, Dynamic, BaseException]
VAULT_HEADER = "$ANSIBLE_VAULT"
ANSIBLE_PACKAGES = frozenset({"ansible", "ansible_collections", "ansiblelint"})
EMPTY_SECTION_RULES = frozenset({"complexity", "name", "role-name", "var-naming"})
SECTION_KINDS = frozenset({"handlers", "meta", "playbook", "tasks"})
ROLE_SECTIONS = frozenset({"dependencies", "roles"})
SECTIONS = ROLE_SECTIONS | {"handlers", "post_tasks", "pre_tasks", "tasks", "vars"}


def is_plugin_alias(path: bytes) -> bool:
    """Tell whether a plugin file is a link to a plugin of another name.

    Parameters
    ----------
    path : bytes
        Path of the plugin file.

    Returns
    -------
    bool
        False for a link that keeps the name, such as each input in Bazel's sandbox.

    """
    file = pathlib.Path(os.fsdecode(path))
    return file.resolve().name != file.name


def list_linked_plugins() -> None:
    """Let ansible-doc list plugins that are links.

    It skips every link as an alias, so in Bazel's sandbox it lists none, and
    ansible-lint then rejects every become method.
    """
    listing: Dynamic = importlib.import_module("ansible.plugins.list")
    path = types.SimpleNamespace(**{**vars(os.path), "islink": is_plugin_alias})
    listing.os = types.SimpleNamespace(**{**vars(os), "path": path})


def take_defaults_unparsed() -> None:
    """Let Ansible take the result of a templated default as it is.

    It parses the text as Python, which prints a warning for some paths, such as
    one with a part `1if`.
    """
    manager = import_module("ansible.config.manager")
    environment = import_module("jinja2").Environment()

    def from_string(text: str) -> Dynamic:
        expression = text.removeprefix("{{").removesuffix("}}")
        return types.SimpleNamespace(render=environment.compile_expression(expression))

    manager.NativeEnvironment = lambda: types.SimpleNamespace(from_string=from_string)


def shim_main(name: str, args: Sequence[str]) -> int:
    """Run one ansible CLI in-process under its shim name.

    Parameters
    ----------
    name : str
        Shim name, a key of SHIM_MODULES.
    args : Sequence[str]
        Arguments passed to the CLI.

    Returns
    -------
    int
        The CLI's exit code.

    """
    take_defaults_unparsed()
    entry = import_module(SHIM_MODULES[name]).main
    if name == "ansible-doc":
        list_linked_plugins()
    sys.argv = [name, *list(args)]
    return int(entry())


def write_shims(directory: str, script: str) -> str:
    """Write one executable shim per ansible CLI and return the directory.

    Windows finds a program only by an ending in PATHEXT, so it gets `.cmd` files.

    Parameters
    ----------
    directory : str
        Directory that receives the shims.
    script : str
        Entry point each shim re-invokes.

    Returns
    -------
    str
        The shim directory.

    """
    root = pathlib.Path(directory)
    root.mkdir(parents=True, exist_ok=True)
    for name in SHIM_MODULES:
        command = [sys.executable, script, "--ansible-shim", name]
        if IS_WINDOWS:
            path = root / f"{name}.cmd"
            body = f"@{subprocess.list2cmdline(command)} %*\n"
        else:
            path = root / name
            body = f'#!/bin/sh\nexec {shlex.join(command)} "$@"\n'
        path.write_text(body, encoding="utf-8")
        path.chmod(SHIM_MODE)
    return directory


def prepare_env(environ: MutableMapping[str, str], collections: str = "") -> str:
    """Export import roots, shim PATH, cache dirs and the collections path into environ.

    Windows also gets a home directory, which a quality action does not pass and
    without which `~` in a path is an error.

    Parameters
    ----------
    environ : MutableMapping[str, str]
        Environment to update.
    collections : str
        Value for ANSIBLE_COLLECTIONS_PATH; empty leaves it unset.

    Returns
    -------
    str
        The shim directory now on PATH.

    """
    tmp = pathlib.Path(
        environ.get("TMPDIR") or environ.get("TEMP") or tempfile.gettempdir()
    )
    sites = [str(site) for site in site_packages()]
    existing = environ.get("PYTHONPATH", "")
    if existing:
        sites.append(existing)
    if sites:
        environ["PYTHONPATH"] = os.pathsep.join(sites)
    shims = write_shims(str(tmp / "ansible-bin"), SCRIPT)
    environ["PATH"] = shims
    home = str(tmp / "ansible-home")
    environ.setdefault("ANSIBLE_HOME", home)
    if IS_WINDOWS:
        environ["USERPROFILE"] = home
    environ.setdefault("ANSIBLE_LOCAL_TEMP", str(tmp / "ansible-local"))
    environ.setdefault("XDG_CACHE_HOME", str(tmp / "ansible-cache"))
    environ["ANSIBLE_COLLECTIONS_SCAN_SYS_PATH"] = "False"
    environ.pop("ANSIBLE_COLLECTIONS_PATH", None)
    environ.pop("ANSIBLE_COLLECTIONS_PATHS", None)
    if collections:
        environ["ANSIBLE_COLLECTIONS_PATH"] = collections
    environ["ANSIBLE_LINT_SKIP_SCHEMA_UPDATE"] = "1"
    return shims


class RuleGuard:
    """Context manager that collects the exception of one rule and hides it.

    ansible-lint logs such an exception, skips the rest of the file for that rule
    and counts the rule as passed.
    """

    def __init__(
        self, crashes: list[Crash], rule: Dynamic, file: Dynamic, task: Dynamic
    ) -> None:
        """Guard one call of a rule.

        Parameters
        ----------
        crashes : list[Crash]
            List that receives the exception.
        rule : Dynamic
            Rule that is called.
        file : Dynamic
            File that the rule reads.
        task : Dynamic
            Task that the rule reads, or None for the whole file.

        """
        self.crashes = crashes
        self.rule = rule
        self.file = file
        self.task = task

    def __enter__(self) -> None:
        """Start the guarded call."""

    def __exit__(
        self,
        kind: type[BaseException] | None,
        error: BaseException | None,
        trace: types.TracebackType | None,
    ) -> bool:
        """Collect the exception, unless the rule had nothing to check.

        Parameters
        ----------
        kind : type[BaseException] | None
            Type of the exception.
        error : BaseException | None
            The exception, or None when the call succeeded.
        trace : types.TracebackType | None
            Traceback of the exception.

        Returns
        -------
        bool
            Whether the exception stops here.

        """
        if not isinstance(error, (Exception, SystemExit)):
            return False
        if not nothing_to_check(self.rule, self.file, error):
            self.crashes.append((self.rule, self.task, error))
        return True


def nothing_to_check(rule: Dynamic, file: Dynamic, error: BaseException) -> bool:
    """Tell whether an exception only says that a valid file has nothing to check.

    Parameters
    ----------
    rule : Dynamic
        Rule that raised.
    file : Dynamic
        File that the rule read.
    error : BaseException
        The exception.

    Returns
    -------
    bool
        True for a vault file without its password, and for a module that the args
        rule cannot import here because it needs a library of the managed host or
        because it runs `main()` on import.

    """
    if isinstance(error, import_module("ansible.parsing.vault").AnsibleVaultError):
        return str(file.content).startswith(VAULT_HEADER)
    if rule.id != "args":
        return False
    if isinstance(error, ModuleNotFoundError):
        expected = str(error.name).partition(".")[0] not in ANSIBLE_PACKAGES
    else:
        expected = (
            isinstance(error, SystemExit)
            or type(error).__name__ == "ValidationPassedError"
        )
    if expected:
        logging.getLogger("ansiblelint").warning(
            "Rule args did not check a module in %s: %r", file, error
        )
    return expected


def as_ansible_reads(entry: Dynamic) -> Dynamic:
    """Copy a play, task, role or meta file the way Ansible reads it.

    Ansible takes an empty section as an absent one, ignores an empty task and
    accepts `name` for `role`. The rules in EMPTY_SECTION_RULES raise on these.

    Parameters
    ----------
    entry : Dynamic
        Parsed YAML.

    Returns
    -------
    Dynamic
        The copy, or the same object if it is not a mapping.

    """
    if not isinstance(entry, dict):
        return entry
    copied: Dynamic = copy.copy(entry)
    for key in SECTIONS.intersection(entry):
        if entry[key] is None:
            del copied[key]
        elif isinstance(entry[key], list):
            items = [as_ansible_reads(item) for item in entry[key] if item is not None]
            copied[key] = named_roles(items) if key in ROLE_SECTIONS else items
    return copied


def named_roles(roles: Sequence[Dynamic]) -> list[Dynamic]:
    """Give each role that is written with `name` the equal `role` key.

    Parameters
    ----------
    roles : Sequence[Dynamic]
        Copied entries of a role list.

    Returns
    -------
    list[Dynamic]
        The entries, without dependencies that only name a download source.

    """
    named = []
    for role in roles:
        if isinstance(role, dict) and "role" not in role:
            if "name" in role:
                role["role"] = role["name"]
            elif "src" in role:
                continue
        named.append(role)
    return named


def tolerate_empty_sections(rule: Dynamic) -> None:
    """Let one rule read files the way Ansible does.

    Parameters
    ----------
    rule : Dynamic
        Rule to change.

    """
    matchyaml = rule.matchyaml

    def check_yaml(file: Dynamic) -> Dynamic:
        data = file.data
        if file.kind not in SECTION_KINDS or not data:
            return matchyaml(file)
        file.state = (
            [as_ansible_reads(entry) for entry in data]
            if isinstance(data, list)
            else as_ansible_reads(data)
        )
        try:
            return matchyaml(file)
        finally:
            file.state = data

    rule.matchyaml = check_yaml


class BecomeMethods:
    """The become methods that Ansible knows, listed when they are first read."""

    def __init__(self, load: Callable[[], Sequence[str]]) -> None:
        """Keep how to list the methods.

        Parameters
        ----------
        load : Callable[[], Sequence[str]]
            Lists the methods with `ansible-doc`.

        """
        self.load = load

    def __contains__(self, name: object) -> bool:
        """Tell whether Ansible knows a method.

        Parameters
        ----------
        name : object
            Name of the method.

        Returns
        -------
        bool
            Whether the name is listed.

        """
        return name in self.load()

    def __iter__(self) -> Iterator[str]:
        """Go through the names.

        Returns
        -------
        Iterator[str]
            The sorted names.

        """
        return iter(self.load())


def list_become_methods_late(rule: Dynamic) -> None:
    """Let the schema rule start `ansible-doc` only for a file with a become method.

    Parameters
    ----------
    rule : Dynamic
        Rule to change.

    """
    kind = type(rule)
    checks = kind.field_checks.fget

    def load(checked: Dynamic) -> Sequence[str]:
        (methods,) = checks(checked).values()
        return [str(method) for method in methods]

    kind.field_checks = property(
        lambda self: {"become_method": BecomeMethods(lambda: load(self))}
    )


def guard_rule(rule: Dynamic, crashes: list[Crash]) -> None:
    """Collect what one rule raises and go on with the next task.

    Rules get a task without its empty keywords, which Ansible takes as absent.
    What a module prints on import stays out of the report on stdout.

    Parameters
    ----------
    rule : Dynamic
        Rule to change.
    crashes : list[Crash]
        List that receives the exceptions.

    """
    if rule.id in EMPTY_SECTION_RULES:
        tolerate_empty_sections(rule)
    if rule.id == "schema":
        list_become_methods_late(rule)
    matchtask = rule.matchtask

    def check_task(task: Dynamic, file: Dynamic = None) -> Dynamic:
        with RuleGuard(crashes, rule, file, task):
            keywords = task.normalized_task
            for key in [key for key, value in keywords.items() if value is None]:
                del keywords[key]
            with contextlib.redirect_stdout(sys.stderr):
                return matchtask(task, file=file)
        return []

    def guard_file(method: Dynamic) -> Dynamic:
        def check_file(file: Dynamic) -> Dynamic:
            with RuleGuard(crashes, rule, file, None):
                return method(file)
            return []

        return check_file

    rule.matchtask = check_task
    for name in ("matchlines", "matchtasks", "matchyaml"):
        setattr(rule, name, guard_file(getattr(rule, name)))


def crash_findings(
    rules: Dynamic, file: Dynamic, crashes: Sequence[Crash]
) -> list[Dynamic]:
    """Turn the exceptions of one file into internal-error findings.

    Parameters
    ----------
    rules : Dynamic
        ansible-lint's rule collection.
    file : Dynamic
        File that was checked.
    crashes : Sequence[Crash]
        Exceptions raised on the file.

    Returns
    -------
    list[Dynamic]
        One finding per exception. None if `exclude_paths` names the file, which
        ansible-lint itself ignores for a file on its command line.

    """
    if not crashes:
        return []
    runner = import_module("ansiblelint.runner").Runner(
        rules=rules, exclude_paths=rules.options.exclude_paths
    )
    listed = copy.copy(file)
    listed.explicit = False
    if runner.is_excluded(listed):
        return []
    match_error = import_module("ansiblelint.errors").MatchError
    findings = []
    for rule, task, error in crashes:
        subject, line = "this file", 1
        if task is not None:
            if "internal-error" in task.skip_tags:
                continue
            name = task.raw_task.get("name")
            subject = f'task "{name}"' if name else "a task without a name"
            line = task.line
        findings.append(
            match_error(
                message=f"Rule {rule.id} could not check {subject}: "
                f"{type(error).__name__}: {error}",
                lineno=line,
                lintable=file,
                rule=rules["internal-error"],
            )
        )
    return findings


def report_rule_errors() -> None:
    """Report a rule that raised as ansible-lint's own internal-error finding.

    ansible-lint counts such a rule as passed. The findings are added after its
    tag filter, so a config that selects some tags cannot hide them. They follow
    `warn_list`, which ansible-lint does not read for its internal rules.
    """
    crashes: list[Crash] = []
    collection = import_module("ansiblelint.rules").RulesCollection
    register, run = collection.register, collection.run

    def register_rule(rules: Dynamic, rule: Dynamic, **kwargs: Dynamic) -> None:
        guard_rule(rule, crashes)
        register(rules, rule, **kwargs)

    def run_rules(
        rules: Dynamic, file: Dynamic, *args: Dynamic, **kwargs: Dynamic
    ) -> list[Dynamic]:
        crashes.clear()
        found = list(run(rules, file, *args, **kwargs))
        return found + crash_findings(rules, file, crashes)

    collection.register, collection.run = register_rule, run_rules
    options = import_module("ansiblelint.config").options
    internal_error = import_module("ansiblelint._internal.rules").RuntimeErrorRule
    internal_error.options = property(lambda _rule: options)


def hide_ignored_findings() -> None:
    """Leave the findings that the ignore file lists out of the report.

    They do not fail ansible-lint, unless the config is strict, but its SARIF report
    lists them without a mark.
    """
    app = import_module("ansiblelint.app").App
    render = app.render_matches

    def render_matches(self: Dynamic, matches: Sequence[Dynamic]) -> None:
        strict = self.options.strict
        render(self, [match for match in matches if strict or not match.ignored])

    app.render_matches = render_matches


def fix_what_the_command_line_names() -> None:
    """Fix the rules that `--fix` names, whatever the config says.

    A `write_list` in the config replaces those of `--fix`, and turns a run that only
    reports into one that also fixes. A rule in `--fix` that the profile leaves out
    ends ansible-lint.
    """
    fix_action = import_module("ansiblelint.cli").WriteArgAction

    def merge_fixes(from_file: Dynamic, from_cli: Dynamic) -> Dynamic:
        del from_file
        return from_cli

    fix_action.merge_fix_list_config = staticmethod(merge_fixes)
    collection = import_module("ansiblelint.rules").RulesCollection
    known_tags = collection.known_transform_tags

    def known_transform_tags(rules: Dynamic) -> list[str]:
        return sorted({*known_tags(rules), *rules.options.write_list})

    collection.known_transform_tags = known_transform_tags


def explain_a_broken_config() -> None:
    """Report a broken config or ignore file in one line, with its path in the project.

    ansible-lint shows a traceback for a config that is not YAML and for an ignored
    path without a rule, and names the scratch copy of the config.
    """
    cli: Dynamic = importlib.import_module("ansiblelint.cli")
    loaders = import_module("ansiblelint.loaders")
    parse, read_config_and_flags = loaders.yaml_load_safe, cli.get_config
    yaml = import_module("yaml")
    stop, validate = vars(cli)["_fatal_config_error"], cli.validate_file_schema

    def stop_with_project_path(message: str) -> None:
        stop(message.replace(f"{pathlib.Path.cwd().resolve().as_posix()}/", ""))

    def validate_config(file: Dynamic) -> Dynamic:
        text = file.content
        try:
            parse(text)
        except yaml.MarkedYAMLError as error:
            mark = error.problem_mark
            line, column = mark.line, mark.column
            reason = ": ".join(filter(None, (error.context, error.problem)))
        except yaml.reader.ReaderError as error:
            # Why: libyaml counts the position in bytes.
            before = text.encode()[: error.position].decode()
            line = before.count("\n")
            column, reason = len(before.rpartition("\n")[2]), error.reason
        else:
            return validate(file)
        path = file.abspath.resolve().as_posix()
        stop_with_project_path(
            f"{path}:{line + 1}:{column + 1}: invalid YAML: {reason}"
        )
        return []

    def get_config(arguments: list[str]) -> Dynamic:
        options = read_config_and_flags(arguments)
        # Why: ansible-lint reads the ignore file last, after its warnings.
        try:
            loaders.load_ignore_txt(options.ignore_file)
        except IndexError:
            # Why: the error itself does not say which line the parser was at.
            parser = inspect.trace()[-1].frame.f_locals
            path, entry = parser["ignore_file"], parser["line"]
            with pathlib.Path(path).open(encoding="utf-8") as file:
                line = list(file).index(entry) + 1
            stop_with_project_path(
                f"{path}:{line}: a rule is missing after the path {parser['path']!r}"
            )
        return options

    cli.__dict__["_fatal_config_error"] = stop_with_project_path
    cli.validate_file_schema = validate_config
    cli.get_config = get_config


def name_modules_like_ansible() -> None:
    """Import a module under the full name that Ansible's plugin loader gives it.

    The args rule takes the short name instead when a task does. The relative
    imports of `setup` and `set_fact` fail then, and `tempfile` replaces Python's
    own module.
    """
    utils: Dynamic = importlib.import_module("ansiblelint.utils")
    load = utils.load_plugin

    def load_plugin(name: str) -> Dynamic:
        plugin = copy.copy(load(name))
        plugin.plugin_resolved_name = vars(plugin)["_python_module_name"]
        return plugin

    utils.load_plugin = load_plugin


def read_config() -> dict[str, Dynamic]:
    """Read Ansible's settings, which `ansible-config dump` prints.

    Returns
    -------
    dict[str, Dynamic]
        The value of each setting by its name.

    """
    constants: Dynamic = importlib.import_module("ansible.constants")
    config = constants.config
    return {
        name: config.get_config_value(name, variables=vars(constants))
        for name in config.get_configuration_definitions(ignore_private=True)
    }


def answer_without_ansible_commands() -> None:
    """Keep ansible-lint from starting a command for what this process knows.

    It runs `ansible-config dump` and `ansible --version` on each start. The settings
    are passed as values: ansible-compat parses a dump as Python, which prints a
    warning for some random names of Ansible's temporary directory.
    """
    runtime: Dynamic = importlib.import_module("ansible_compat.runtime")
    load_config = runtime.AnsibleConfig

    def ansible_config(**kwargs: Dynamic) -> Dynamic:
        return load_config(data=read_config(), **kwargs)

    runtime.AnsibleConfig = ansible_config
    version = runtime.Version(import_module("ansible.release").__version__)
    runtime.Runtime.version = property(lambda _runtime: version)


def main(argv: Sequence[str] | None = None) -> int:
    """Run ansible-lint, or one ansible shim when invoked as a dispatcher.

    Parameters
    ----------
    argv : Sequence[str] | None
        Command line without the program name; defaults to sys.argv.

    Returns
    -------
    int
        The exit code.

    """
    args = list(sys.argv[1:] if argv is None else argv)
    if IS_WINDOWS:
        ansible_windows.install(SCRIPT, SHIM_MODULES)
    if args[:1] == ["--ansible-shim"]:
        return shim_main(args[1], args[2:])
    collections = ""
    if args[:1] == [COLLECTIONS_FLAG]:
        if len(args) < COLLECTIONS_ARGS:
            sys.stderr.write(f"ansible_lint: {COLLECTIONS_FLAG} needs a value\n")
            return USAGE_ERROR
        collections = args[1]
        args = args[2:]
    shims = prepare_env(os.environ, collections)
    sys.argv = [str(pathlib.Path(shims, "ansible-lint")), *args]
    take_defaults_unparsed()
    entry = import_module("ansiblelint.__main__").__dict__["_run_cli_entrypoint"]
    explain_a_broken_config()
    name_modules_like_ansible()
    report_rule_errors()
    hide_ignored_findings()
    fix_what_the_command_line_names()
    answer_without_ansible_commands()
    return int(entry())


if __name__ == "__main__":
    sys.exit(main())
