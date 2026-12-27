"""Read one requirements file with the pip of the pinned Python."""

import dataclasses
import ensurepip
import importlib
import json
import optparse
import pathlib
import re
import sys
import urllib.parse
from typing import Any, Protocol

BUNDLED = pathlib.Path(ensurepip.__file__).parent / "_bundled"
sys.path[:0] = [str(wheel) for wheel in BUNDLED.glob("pip-*.whl")]

constructors: Any = importlib.import_module("pip._internal.req.constructors")
exceptions: Any = importlib.import_module("pip._internal.exceptions")
req_file: Any = importlib.import_module("pip._internal.req.req_file")
sessions: Any = importlib.import_module("pip._internal.network.session")
utils: Any = importlib.import_module("pip._vendor.packaging.utils")

MOVED = {"extra_index_urls", "index_url", "no_index", "require_hashes"}
SHOWN = {
    "features_enabled": "use-feature",
    "format_control": "no-binary or --only-binary",
    "trusted_hosts": "trusted-host",
}


def without_login(url: str) -> str:
    """Drop the login from a URL.

    Parameters
    ----------
    url : str
        A URL.

    Returns
    -------
    str
        The URL, with the user name kept only for SSH, where it is no secret.

    """
    parts = urllib.parse.urlsplit(url)
    login, at, host = parts.netloc.rpartition("@")
    user = login.partition(":")[0] if parts.scheme.endswith("ssh") else ""
    return urllib.parse.urlunsplit(
        parts._replace(netloc=(user + at if user else "") + host)
    )


def is_local(text: str) -> bool:
    """Tell if a requirement names a file or folder.

    Parameters
    ----------
    text : str
        A requirement line without its options.

    Returns
    -------
    bool
        True for a path and a `file:` URL.

    """
    asked = text.partition(";")[0].strip()
    target = asked.partition(" @ ")[2].strip() or asked
    if target.startswith("file:"):
        return True
    return "://" not in target and (
        target.startswith(".") or "/" in target or "\\" in target
    )


class Line(Protocol):
    """One line that pip read."""

    constraint: bool
    filename: str
    is_editable: bool
    lineno: int
    opts: optparse.Values
    requirement: str


@dataclasses.dataclass
class Reader:
    """The packages, settings and remains of one requirements file."""

    source: pathlib.Path
    settings: dict[str, str] = dataclasses.field(default_factory=dict)
    unmoved: list[dict[str, Any]] = dataclasses.field(default_factory=list)

    def leave(self, line: Line, what: str, following: str) -> None:
        """Record what the manifest does not hold.

        Parameters
        ----------
        line : Line
            The parsed line.
        what : str
            What stays behind.
        following : str
            What the user does about it.

        """
        own = pathlib.Path(line.filename) == self.source
        place = (
            "" if own else f" in {pathlib.PurePath(line.filename).name}:{line.lineno}"
        )
        self.unmoved.append(
            {
                "line": line.lineno if own else None,
                "what": what + place,
                "next": following,
            }
        )

    def options(self, line: Line) -> None:
        """Read a line that holds options only.

        Parameters
        ----------
        line : Line
            The parsed line.

        """
        indexes = [(url, "extra") for url in line.opts.extra_index_urls or []]
        if line.opts.index_url:
            indexes.append((line.opts.index_url, "default"))
        for url, kind in indexes:
            shown = without_login(url)
            self.settings[shown] = kind
            if shown != url:
                self.leave(line, f"the login for {shown}", "give it to uv yourself")
        unset = req_file.build_parser().get_default_values()
        for name, value in vars(line.opts).items():
            if name not in MOVED and value and value != getattr(unset, name, None):
                option = SHOWN.get(name, name.replace("_", "-"))
                self.leave(line, f"--{option}", "set it under [tool.uv] if you need it")

    def requirement(self, line: Line) -> dict[str, Any] | None:
        """Read a line that names a package.

        Parameters
        ----------
        line : Line
            The parsed line.

        Returns
        -------
        dict[str, Any] | None
            The package, or None when it has no place in the manifest.

        """
        text = line.requirement
        if is_local(text):
            following = "depend on the Bazel target of that folder, and add the packages it needs"
            self.leave(line, text, following)
            return None
        read = (
            constructors.install_req_from_editable
            if line.is_editable
            else constructors.install_req_from_line
        )
        found = read(text)
        if found.req is None:
            self.leave(
                line, without_login(text), "add it with its name, as `name @ url`"
            )
            return None
        requirement = str(found.req.specifier)
        if found.link:
            address = found.link.url_without_fragment
            url = without_login(address)
            if url != address:
                self.leave(line, f"the login for {url}", "give it to uv yourself")
            folder = found.link.subdirectory_fragment
            requirement = f"@ {url}" + (f"#subdirectory={folder}" if folder else "")
        return {
            "name": utils.canonicalize_name(found.req.name),
            "requirement": requirement,
            "options": [
                ",".join(sorted(found.req.extras)),
                str(found.markers or "").replace('"', "'"),
            ],
            "line": line.lineno if pathlib.Path(line.filename) == self.source else None,
        }

    def read(
        self, file: pathlib.Path
    ) -> tuple[list[dict[str, Any]], dict[str, list[Line]]]:
        """Read a file and all it includes.

        Parameters
        ----------
        file : pathlib.Path
            The requirements file.

        Returns
        -------
        tuple[list[dict[str, Any]], dict[str, list[Line]]]
            The packages, and the constraints of each package.

        """
        packages = []
        constraints: dict[str, list[Line]] = {}
        parser = req_file.RequirementsFileParser(
            sessions.PipSession(), req_file.get_line_parser(None)
        )
        for line in parser.parse(str(file), constraint=False):
            if line.requirement is None:
                self.options(line)
            elif line.constraint:
                name = utils.canonicalize_name(
                    re.split(r"[^\w.-]", line.requirement)[0]
                )
                constraints.setdefault(name, []).append(line)
            elif (package := self.requirement(line)) is not None:
                packages.append(package)
        return packages, constraints

    def constrained(
        self, packages: list[dict[str, Any]], constraints: dict[str, list[Line]]
    ) -> None:
        """Add the constraints to the packages they are for.

        Parameters
        ----------
        packages : list[dict[str, Any]]
            The packages, changed in place.
        constraints : dict[str, list[Line]]
            The constraints of each package.

        """
        listed = {package["name"] for package in packages}
        for name, lines in constraints.items():
            for line in lines:
                limit = self.requirement(line) if name in listed else None
                if (
                    limit is None
                    or limit["requirement"].startswith("@")
                    or limit["options"][1]
                ):
                    following = "add it to constraint-dependencies under [tool.uv] if you need it"
                    self.leave(
                        line, f"constraint {without_login(line.requirement)}", following
                    )
                    continue
                for package in packages:
                    if package["name"] == name and not package[
                        "requirement"
                    ].startswith("@"):
                        both = {package["requirement"], limit["requirement"]} - {""}
                        package["requirement"] = ",".join(sorted(both))


def project(source: pathlib.Path) -> dict[str, Any]:
    """Read the packages of a requirements file.

    Parameters
    ----------
    source : pathlib.Path
        The file. A `.in` file of the same name lists the packages that it was compiled from.

    Returns
    -------
    dict[str, Any]
        The packages, settings and remains, as dx reads them.

    """
    asked = source.with_suffix(".in")
    compiled = source.suffix == ".txt" and asked.is_file()
    reader = Reader(source)
    packages, constraints = reader.read(source)
    if compiled:
        locked: dict[str, list[dict[str, Any]]] = {}
        for package in packages:
            locked.setdefault(package["name"], []).append(package)
        settings = reader.settings
        reader = Reader(asked)
        reader.settings.update(settings)
        listed, _ = reader.read(asked)
        packages = []
        for package in listed:
            found = locked.get(package["name"], [package])
            packages += [
                {
                    **package,
                    "line": None,
                    "requirement": pin["requirement"],
                    "options": [
                        package["options"][0],
                        pin["options"][1] if len(found) > 1 else package["options"][1],
                    ],
                }
                for pin in found
            ]
        for left in reader.unmoved:
            if left["line"] is not None:
                left["what"] += f" in {asked.name}:{left['line']}"
                left["line"] = None
    else:
        reader.constrained(packages, constraints)
    words = re.sub(r"requirements", "-", source.stem.lower())
    group = re.sub(r"[^a-z0-9]+", "-", words).strip("-")
    for package in packages:
        package["groups"] = [group] if group else []
    return {
        "packages": packages,
        "settings": reader.settings,
        "unmoved": reader.unmoved,
    }


if __name__ == "__main__":
    try:
        result = project(pathlib.Path(sys.argv[1]))
    except exceptions.PipError as error:
        sys.exit(str(error))
    pathlib.Path(sys.argv[2]).write_text(json.dumps(result), encoding="utf-8")
