"""Print the packages one Python project file lists, read by the tool that owns it."""

import contextlib
import functools
import importlib.abc
import importlib.machinery
import itertools
import json
import os
import pathlib
import re
import sys
import tomllib
import types
import urllib.parse
from collections.abc import Callable, Iterable, Iterator, Mapping
from typing import Any, override

import setuptools
import yaml
from packaging.dependency_groups import resolve_dependency_groups
from packaging.markers import Marker
from packaging.requirements import InvalidRequirement, Requirement
from packaging.specifiers import SpecifierSet
from packaging.utils import canonicalize_name
from pip._internal.network.session import PipSession
from pip._internal.req import req_file
from poetry.core.constraints.version import Version
from poetry.core.factory import Factory
from setuptools import build_meta
from setuptools._reqs import parse_strings

type Dynamic = Any
type Table = Mapping[str, Dynamic]

MAIN_NAMES = frozenset(
    {
        "",
        "base",
        "common",
        "core",
        "default",
        "install",
        "lock",
        "main",
        "prod",
        "production",
        "requirements",
        "runtime",
    }
)
PLATFORMS = tuple(
    {
        "os_name": os_name,
        "platform_machine": machine,
        "platform_system": system,
        "sys_platform": platform,
    }
    for os_name, platform, system, machines in (
        ("posix", "linux", "Linux", ("x86_64", "aarch64")),
        ("posix", "darwin", "Darwin", ("x86_64", "arm64")),
        ("nt", "win32", "Windows", ("AMD64", "ARM64")),
    )
    for machine in machines
)
PINNED = ".".join(str(part) for part in sys.version_info[:3])
MINOR = PINNED.rpartition(".")[0]
PYPI_HOSTS = frozenset({"pypi.org", "pypi.python.org"})
BY_HAND = "add it by hand"
MARKER_KEYS = (
    "implementation_name",
    "implementation_version",
    "os_name",
    "platform_machine",
    "platform_python_implementation",
    "platform_release",
    "platform_system",
    "platform_version",
    "python_full_version",
    "python_version",
    "sys_platform",
)


class Project:
    """What one project file asks for."""

    def __init__(self, source: pathlib.Path) -> None:
        """Start with the file and no packages."""
        self.source = source
        self.own = ""
        self.packages: list[dict[str, Dynamic]] = []
        self.settings: dict[str, str] = {
            "python": sys.executable,
            "python-version": MINOR,
        }
        self.unmoved: list[dict[str, Dynamic]] = []

    def leave(self, what: str, following: str, line: int | None = None) -> None:
        """Name something that does not move and what to do about it."""
        self.unmoved.append({"line": line, "next": following, "what": what})

    def scripts(self, names: Iterable[str]) -> None:
        """Name the commands that the old tool ran."""
        if listed := ", ".join(names):
            self.leave(
                f"the scripts {listed}", "write a python_binary for the ones you need"
            )

    def name(self, name: str) -> None:
        """Set the name of the project itself."""
        if name:
            self.own = canonicalize_name(name)
            self.settings["name"] = self.own

    def add(self, text: str, group: str = "", line: int | None = None) -> None:
        """Add one requirement as pip writes it to one group; main has no name."""
        requirement = Requirement(text)
        if requirement.url is not None and not self.reachable(
            requirement.name, requirement.url, line
        ):
            return
        needed, marker = where_needed(requirement.marker)
        if not needed:
            return
        self.packages.append(
            {
                "groups": [group] if group else [],
                "line": line,
                "name": canonicalize_name(requirement.name),
                "options": sorted(requirement.extras),
                "requirement": f" @ {requirement.url}"
                if requirement.url is not None
                else str(requirement.specifier),
                "when": marker,
            }
        )

    def reachable(self, name: str, url: str, line: int | None = None) -> bool:
        """Return whether a direct reference works outside this computer."""
        parts = urllib.parse.urlsplit(url)
        if parts.scheme in {"", "file"}:
            self.local(name, parts.path or url, line)
            return False
        has_password = parts.password is not None
        if has_password or (
            parts.username is not None and parts.scheme.endswith("https")
        ):
            self.leave(
                f"{name} from {without_login(url)}",
                "its address holds a login; add it by hand without the login",
                line,
            )
            return False
        return True

    def local(self, name: str, path: str, line: int | None = None) -> None:
        """Leave a path out, silently when it is a project whose own files count."""
        below = path.partition("[")[0].removeprefix("/${PROJECT_ROOT}/")
        folder = self.source.parent / below
        names = ("pyproject.toml", "setup.py", "setup.cfg")
        if folder == self.source.parent or any(
            (folder / own).is_file() for own in names
        ):
            return
        what = f"the path {below}" if name == path else f"{name} from the path {below}"
        self.leave(what, "build it with Bazel instead", line)

    def index(
        self, url: str, name: str = "", *, default: bool = False, explicit: bool = False
    ) -> str:
        """Add one package index without its login and return its name."""
        parts = urllib.parse.urlsplit(url)
        host = parts.hostname or ""
        if host in PYPI_HOSTS:
            return ""
        name = index_name(name or host)
        self.settings[f"index:{name}"] = without_login(url)
        if default:
            self.settings["default-index"] = name
        if explicit:
            self.settings[f"explicit:{name}"] = "true"
        if parts.netloc != parts.netloc.rpartition("@")[2]:
            variable = name.upper().replace("-", "_")
            self.leave(
                f"the login of the package index {name}",
                f"set UV_INDEX_{variable}_USERNAME and UV_INDEX_{variable}_PASSWORD",
            )
        return name

    def lock(self, versions: Iterable[tuple[str, str]]) -> None:
        """Keep the locked version of each package that has only one."""
        found: dict[str, set[str]] = {}
        for name, version in versions:
            found.setdefault(canonicalize_name(name), set()).add(version)
        for name, several in found.items():
            if len(several) == 1:
                self.settings[f"locked:{name}"] = next(iter(several))

    def runs_on(self, python: str) -> None:
        """Say so when the project excludes the Python that dx pins."""
        if python and not SpecifierSet(python).contains(PINNED, prereleases=True):
            self.leave(f"Python {python}", f"dx runs Python {PINNED}")

    def expand_own_extras(self) -> None:
        """Replace the project's requirements on its own extras by their packages."""
        own = [each for each in self.packages if each["name"] == self.own]
        others = [each for each in self.packages if each["name"] != self.own]
        for _ in own:
            for each in own:
                wanted = {
                    f"extra:{canonicalize_name(extra)}" for extra in each["options"]
                }
                for other in itertools.chain(own, others):
                    if wanted.intersection(other["groups"]):
                        other["groups"] = (
                            []
                            if not each["groups"]
                            else sorted({*other["groups"], *each["groups"]})
                        )
        self.packages = others

    def text(self) -> str:
        """Return the project as JSON."""
        self.expand_own_extras()
        return json.dumps(
            {
                "packages": self.packages,
                "settings": self.settings,
                "unmoved": self.unmoved,
            }
        )


def where_needed(marker: Marker | None) -> tuple[bool, str]:
    """Return whether any platform needs a package, and the marker if some do not."""
    if marker is None:
        return True, ""
    python = {
        "extra": "",
        "implementation_name": "cpython",
        "platform_python_implementation": "CPython",
        "python_full_version": PINNED,
        "python_version": MINOR,
    }
    answers = {marker.evaluate(platform | python) for platform in PLATFORMS}
    return True in answers, str(marker) if len(answers) > 1 else ""


def without_login(url: str) -> str:
    """Return an address without user name and password."""
    parts = urllib.parse.urlsplit(url)
    return urllib.parse.urlunsplit(
        parts._replace(netloc=parts.netloc.rpartition("@")[2])
    )


def index_name(name: str) -> str:
    """Return the name of a package index in the letters that uv allows."""
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def table(value: Dynamic, *keys: str) -> Dynamic:
    """Return the table below some keys, empty when it is not there."""
    for key in keys:
        value = value.get(key, {})
    return value


def toml(path: pathlib.Path) -> dict[str, Dynamic]:
    """Read one TOML file."""
    return tomllib.loads(path.read_text(encoding="utf-8"))


def sibling_lock(project: Project, name: str) -> None:
    """Keep the versions of a lock that lists packages the way Poetry and PDM do."""
    path = project.source.parent / name
    if path.is_file():
        project.lock(
            (package["name"], package["version"])
            for package in toml(path).get("package", [])
            if "version" in package
        )


class MissingType(type):
    """The type of a stand-in that answers everything with itself."""

    def __getattr__(cls, name: str) -> "MissingType":
        """Answer each public name."""
        if name.startswith("__"):
            raise AttributeError(name)
        return cls

    @override
    def __call__(cls, *_args: Dynamic, **_named: Dynamic) -> "MissingType":
        """Answer each call."""
        return cls

    def __iter__(cls) -> Iterator[Dynamic]:
        """List nothing."""
        return iter(())

    def __fspath__(cls) -> str:
        """Name no path."""
        return ""


class Missing(metaclass=MissingType):
    """A stand-in for whatever a build-only module offers."""


class MissingModules(importlib.abc.MetaPathFinder, importlib.abc.Loader):
    """Stand-ins for the build-only modules that a setup.py imports."""

    def __init__(self) -> None:
        """Start with no stand-ins."""
        self.names: set[str] = set()

    @override
    def find_spec(
        self, fullname: str, path: Dynamic = None, target: Dynamic = None
    ) -> importlib.machinery.ModuleSpec:
        """Take each module that no other finder has."""
        del path, target
        self.names.add(fullname.partition(".")[0])
        return importlib.machinery.ModuleSpec(fullname, self, is_package=True)

    @override
    def create_module(self, spec: importlib.machinery.ModuleSpec) -> types.ModuleType:
        """Make a module whose every name is a stand-in."""
        module = types.ModuleType(spec.name)
        module.__dict__["__getattr__"] = functools.partial(getattr, Missing)
        return module

    @override
    def exec_module(self, module: types.ModuleType) -> None:
        """Run nothing."""


def setup_script(project: Project, script: pathlib.Path) -> Dynamic:
    """Run a setup.py up to the point where setuptools knows the project."""
    folder = str(script.parent)
    sys.path.insert(0, folder)

    def run() -> Dynamic:
        return setuptools.distutils.core.run_setup(
            str(script), ["--name"], stop_after="config"
        )

    loaded = set(sys.modules)
    try:
        return run()
    except ImportError:
        for name in set(sys.modules) - loaded:
            del sys.modules[name]
    missing = MissingModules()
    sys.meta_path.append(missing)
    try:
        found = run()
    finally:
        sys.meta_path.remove(missing)
    project.leave(
        f"what setup.py does with {', '.join(sorted(missing.names))}",
        "the import read it without them; check the packages",
    )
    return found


def read_setuptools(project: Project) -> None:
    """Read setup.py, setup.cfg or a pyproject.toml that setuptools fills in."""
    script = project.source.with_name("setup.py")
    if script.is_file():
        with build_meta.no_install_setup_requires():
            found = setup_script(project, script)
    else:
        found = setuptools.Distribution()
        found.parse_config_files()
    project.name(found.metadata.name or "")
    project.runs_on(str(found.python_requires or ""))
    for text in parse_strings(found.install_requires or ()):
        project.add(text)
    for key, listed in (found.extras_require or {}).items():
        extra, _, marker = key.partition(":")
        for text in parse_strings(listed):
            project.add(
                with_marker(text, marker),
                f"extra:{canonicalize_name(extra)}" if extra else "",
            )
    for text in parse_strings(getattr(found, "tests_require", None) or ()):
        project.add(text, "test")
    for text in parse_strings(getattr(found, "setup_requires", None) or ()):
        if canonicalize_name(Requirement(text).name) not in {"setuptools", "wheel"}:
            project.add(text, "build")
    if project.source.name == "pyproject.toml":
        add_groups(project, toml(project.source))


def with_marker(text: str, marker: str) -> str:
    """Return a requirement that also needs a marker."""
    if not marker:
        return text
    requirement = Requirement(text)
    both = f"({requirement.marker}) and ({marker})" if requirement.marker else marker
    requirement.marker = Marker(both)
    return str(requirement)


def add_groups(project: Project, data: Table) -> None:
    """Add the dependency groups of a pyproject.toml."""
    groups = data.get("dependency-groups", {})
    for group in groups:
        for text in resolve_dependency_groups(groups, group):
            project.add(text, canonicalize_name(group))


def read_pyproject(project: Project) -> None:
    """Read a pyproject.toml with the tool that it names."""
    data = toml(project.source)
    if "poetry" in table(data, "tool"):
        read_poetry(project, data)
        return
    standard = table(data, "project")
    dynamic = {"dependencies", "optional-dependencies"}.intersection(
        standard.get("dynamic", ())
    )
    backend = table(data, "build-system").get("build-backend", "setuptools")
    if dynamic and backend.startswith("setuptools"):
        read_setuptools(project)
        return
    project.name(standard.get("name", ""))
    project.runs_on(standard.get("requires-python", ""))
    for key in sorted(dynamic):
        project.leave(f"the {key} that {backend} fills in", "add them by hand")
    for text in standard.get("dependencies", ()):
        project.add(text)
    for extra, listed in table(standard, "optional-dependencies").items():
        for text in listed:
            project.add(text, f"extra:{canonicalize_name(extra)}")
    add_groups(project, data)
    pdm = table(data, "tool", "pdm")
    for group, listed in pdm.get("dev-dependencies", {}).items():
        add_lines(project, "\n".join(listed), canonicalize_name(group))
    for source in pdm.get("source", ()):
        project.index(
            source["url"], source.get("name", ""), default=source.get("name") == "pypi"
        )
    project.scripts(name for name in pdm.get("scripts", {}) if name != "_")
    sibling_lock(project, "pdm.lock")


def read_poetry(project: Project, data: Table) -> None:
    """Read a Poetry project with the parser of Poetry."""
    poetry = Factory().create_poetry(project.source.parent)
    package = poetry.package
    project.name(
        table(data, "project").get("name")
        or table(data, "tool", "poetry").get("name", "")
    )
    if not package.python_constraint.allows(Version.parse(PINNED)):
        project.leave(f"Python {package.python_versions}", f"dx runs Python {PINNED}")
    add_poetry_sources(project, table(data, "tool", "poetry").get("source", ()))
    extras: dict[str, list[str]] = {}
    for extra, listed in package.extras.items():
        for dependency in listed:
            extras.setdefault(dependency.name, []).append(
                f"extra:{canonicalize_name(extra)}"
            )
    for group in package.dependency_group_names(include_optional=True):
        for dependency in package.dependency_group(group).dependencies:
            if group != "main":
                groups = [canonicalize_name(group)]
            elif dependency.is_optional():
                groups = extras.get(dependency.name, [])
            else:
                groups = [""]
            for each in groups:
                add_poetry(project, dependency, each)
    project.scripts(table(data, "tool", "poetry", "scripts"))
    sibling_lock(project, "poetry.lock")


def add_poetry_sources(project: Project, sources: Iterable[Table]) -> None:
    """Add the package indexes of a Poetry project."""
    for source in sources:
        if "url" in source:
            project.index(
                source["url"],
                source["name"],
                default=source.get("default", False)
                or source.get("priority") == "default",
                explicit=source.get("priority") == "explicit",
            )


def add_poetry(project: Project, dependency: Dynamic, group: str) -> None:
    """Add one dependency that Poetry parsed."""
    if dependency.is_directory() or dependency.is_file():
        project.local(dependency.pretty_name, dependency.path.as_posix())
        return
    project.add(dependency.to_pep_508(with_extras=False), group)
    index = index_name(dependency.source_name or "")
    if f"index:{index}" in project.settings:
        project.settings[f"source:{canonicalize_name(dependency.name)}"] = index


def add_table(project: Project, name: str, value: Dynamic, group: str) -> str:
    """Add one entry of the kind that Pipfile and pixi.toml share."""
    if isinstance(value, str):
        value = {"version": value}
    path = str(value.get("path", value.get("file", "")))
    if path and "://" not in path:
        project.local(name, path)
        return ""
    extras = f"[{','.join(value['extras'])}]" if value.get("extras") else ""
    url = path or str(value.get("url", ""))
    if "git" in value:
        revision = next(
            (value[key] for key in ("ref", "rev", "tag", "branch") if key in value), ""
        )
        subdirectory = value.get("subdirectory", "")
        url = "".join(
            (
                "" if value["git"].startswith("git+") else "git+",
                value["git"],
                f"@{revision}" if revision else "",
                f"#subdirectory={subdirectory}" if subdirectory else "",
            )
        )
    version = value.get("version", "*").strip()
    if version == "*":
        version = ""
    elif version[:1].isdigit():
        version = f"=={version}"
    markers = [f"({value['markers']})"] if value.get("markers") else []
    markers.extend(f"{key} {value[key]}" for key in MARKER_KEYS if key in value)
    asked = f"{name}{extras} @ {url} " if url else f"{name}{extras}{version}"
    project.add(f"{asked}; {' and '.join(markers)}" if markers else asked, group)
    return str(value.get("index", ""))


def read_pipfile(project: Project) -> None:
    """Read a Pipfile and the versions of its lock."""
    data = toml(project.source)
    names: dict[str, str] = {}
    for position, source in enumerate(data.get("source", ())):
        names[source.get("name", "")] = project.index(
            source["url"], source.get("name", ""), default=position == 0
        )
    requires = table(data, "requires")
    if "python_full_version" in requires:
        project.runs_on(f"=={requires['python_full_version']}")
    elif "python_version" in requires:
        project.runs_on(f"=={requires['python_version']}.*")
    tables = {"source", "requires", "scripts", "pipenv", "pipfile"}
    for category in data.keys() - tables:
        group = {"packages": "", "dev-packages": "dev"}.get(
            category, canonicalize_name(category)
        )
        for name, value in data[category].items():
            index = names.get(add_table(project, name, value, group), "")
            if index:
                project.settings[f"source:{canonicalize_name(name)}"] = index
    project.scripts(data.get("scripts", {}))
    lock = project.source.with_name("Pipfile.lock")
    if lock.is_file():
        project.lock(
            (name, package["version"].removeprefix("=="))
            for category, packages in json.loads(
                lock.read_text(encoding="utf-8")
            ).items()
            if category != "_meta"
            for name, package in packages.items()
            if "version" in package
        )


def group_of(path: pathlib.Path) -> str | None:
    """Return the group that a requirements file is for, or None for other names."""
    stem = path.stem.lower()
    is_named = stem.startswith("requirements") or stem.endswith("requirements")
    if not is_named and path.parent.name != "requirements":
        return None
    words = [
        word for word in re.split(r"[-_.]+", stem) if word not in {"requirements", "in"}
    ]
    name = "-".join(words)
    return "" if name in MAIN_NAMES else canonicalize_name(name)


def is_constraints(path: pathlib.Path) -> bool:
    """Return whether the name of a requirements file says that it only limits."""
    words = re.split(r"[-_.]+", path.stem.lower())
    return "constraints" in words


def is_compiled(path: pathlib.Path) -> bool:
    """Return whether pip-compile or uv wrote a file from another file of the project."""
    head = path.read_text(encoding="utf-8", errors="replace")[:400]
    if "autogenerated by" not in head:
        return False
    sources = (
        path.with_suffix(".in"),
        *(path.with_name(name) for name in ("setup.py", "setup.cfg", "pyproject.toml")),
    )
    return any(source.is_file() for source in sources)


def requirement_lines(project: Project, text: str | None) -> Iterator[Dynamic]:
    """Yield each line that pip reads from a file, or from a text in its folder."""
    parse_line = req_file.get_line_parser(None)
    parser = req_file.RequirementsFileParser(PipSession(), parse_line)
    source = str(project.source)
    if text is None:
        yield from parser.parse(source, constraint=False)
        return
    for number, content in req_file.preprocess(text):
        words, options = parse_line(content)
        nested = [
            *((name, False) for name in options.requirements or ()),
            *((name, True) for name in options.constraints or ()),
        ]
        for name, constraint in nested:
            path = name if "://" in name else str(project.source.parent / name)
            yield from parser.parse(path, constraint=constraint)
        if not nested:
            yield req_file.ParsedLine(source, number, words, options, constraint=False)


def add_lines(project: Project, text: str | None, group: str) -> None:
    """Add what pip reads from a file or a text, without files read on their own."""
    for line in requirement_lines(project, text):
        path = pathlib.Path(line.filename)
        own = path == project.source
        if line.constraint and not own:
            project.settings[f"constraint-file:{path.resolve()}"] = ""
        elif not own and group_of(path) is not None:
            continue
        number = line.lineno if own and text is None else None
        if line.requirement is None:
            add_indexes(project, line.opts)
            continue
        try:
            add_line(project, line, group, number)
        except InvalidRequirement as error:
            message = f"line {line.lineno} of {path.name}: {error}"
            raise InvalidRequirement(message) from error


def add_indexes(project: Project, options: Dynamic) -> None:
    """Add the package indexes that an option line names."""
    if options.index_url:
        project.index(options.index_url, default=True)
    for url in options.extra_index_urls or ():
        project.index(url)
    for link in options.find_links or ():
        project.leave(f"the package folder {without_login(link)}", BY_HAND)


def add_constraint(project: Project, text: str) -> None:
    """Limit the version of a package without asking for it."""
    requirement = Requirement(text)
    needed, _ = where_needed(requirement.marker)
    if needed and requirement.url is None:
        name = canonicalize_name(requirement.name)
        project.settings[f"constraint:{name}"] = str(requirement)


def add_line(project: Project, line: Dynamic, group: str, number: int | None) -> None:
    """Add one package line of a requirements file."""
    text = line.requirement
    address, _, marker = text.partition(" ;") if "://" in text else text.partition(";")
    parts = urllib.parse.urlsplit(address)
    is_archive = re.search(r"\.(whl|zip|tar\.\w+)$", address) is not None
    if is_archive or address.startswith((".", "/", "~", "file:")):
        project.local(parts.path, parts.path, number)
        return
    if parts.scheme and " @ " not in address and "://" in address:
        egg = urllib.parse.parse_qs(parts.fragment).get("egg", [""])[0]
        if not egg:
            project.leave(
                without_login(address), "add it by hand with its package name", number
            )
            return
        rest = "&".join(
            each for each in parts.fragment.split("&") if not each.startswith("egg=")
        )
        text = f"{egg} @ {urllib.parse.urlunsplit(parts._replace(fragment=rest))}"
        text = f"{text} ;{marker}" if marker else text
    elif line.is_editable:
        project.local(address, address, number)
        return
    if line.constraint or is_constraints(project.source):
        add_constraint(project, text)
        return
    project.add(text, group, number)


def read_requirements(project: Project) -> None:
    """Read a requirements file with the parser of pip."""
    if not is_compiled(project.source):
        add_lines(project, None, group_of(project.source) or "")
        return
    for line in requirement_lines(project, None):
        if line.requirement is None or line.is_editable or "://" in line.requirement:
            continue
        exact = re.fullmatch(
            r"==([^,*]+)", str(Requirement(line.requirement).specifier)
        )
        if exact:
            project.settings[
                f"locked:{canonicalize_name(Requirement(line.requirement).name)}"
            ] = exact[1]


def read_conda(project: Project) -> None:
    """Read the pip part of a conda environment."""
    data = yaml.safe_load(project.source.read_text(encoding="utf-8"))
    listed = data.get("dependencies") if isinstance(data, dict) else None
    conda = []
    for entry in listed if isinstance(listed, list) else ():
        if isinstance(entry, dict):
            add_lines(project, "\n".join(entry.get("pip") or ()), "")
        else:
            conda.append(entry)
    leave_conda(project, conda)


def leave_conda(project: Project, entries: Iterable[str]) -> None:
    """Name the conda packages, which may have another name on PyPI."""
    names = [
        re.split(r"[\s=<>!~\[]", entry.rpartition("::")[2], maxsplit=1)[0]
        for entry in entries
    ]
    kept = sorted(set(names) - {"pip", "python"})
    if kept:
        project.leave(
            f"the conda packages {', '.join(kept)}",
            "add the ones that PyPI has with dx add",
        )


def read_pixi(project: Project) -> None:
    """Read the PyPI part of a pixi.toml."""
    data = toml(project.source)
    conda: list[str] = []
    parts = [("", data)]
    parts.extend(
        (canonicalize_name(name), part)
        for name, part in data.get("feature", {}).items()
    )
    for group, part in parts:
        for each in (part, *part.get("target", {}).values()):
            conda.extend(each.get("dependencies", {}))
            for name, value in each.get("pypi-dependencies", {}).items():
                add_table(project, name, value, group)
    leave_conda(project, conda)


def reader(name: str) -> Callable[[Project], None]:
    """Return the function that reads files of one name."""
    known: dict[str, Callable[[Project], None]] = {
        "Pipfile": read_pipfile,
        "pixi.toml": read_pixi,
        "pyproject.toml": read_pyproject,
        "setup.cfg": read_setuptools,
        "setup.py": read_setuptools,
    }
    if name in known:
        return known[name]
    return read_conda if name.endswith((".yml", ".yaml")) else read_requirements


def refuse(
    kind: type[BaseException], error: BaseException, _trace: types.TracebackType | None
) -> None:
    """Give the reason in one line."""
    sys.stderr.write(f"{kind.__name__}: {error}\n")


def main(source: str, out: str) -> None:
    """Read one project file and write what it lists."""
    sys.dont_write_bytecode = True
    sys.excepthook = refuse
    path = pathlib.Path(source)
    os.chdir(path.parent)
    project = Project(path)
    with contextlib.redirect_stdout(sys.stderr):
        reader(path.name)(project)
    pathlib.Path(out).write_text(project.text(), encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:])
