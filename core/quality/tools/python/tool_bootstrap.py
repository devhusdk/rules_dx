"""Shared import bootstrap for the pinned Python quality tools."""

import os
import pathlib
import sys
from collections.abc import Iterator
from typing import Any

SITE_PACKAGES = "site-packages"

type Dynamic = Any


def _sites_below(root: pathlib.Path) -> Iterator[pathlib.Path]:
    """Yield each site-packages directory below root, following symlinked directories.

    Runfiles trees link whole external repositories in as symlinked
    directories, which ``Path.rglob`` does not descend into. Directories are
    visited by name, so the import order is the same on every filesystem.
    """
    for current, directories, _ in os.walk(root, followlinks=True):
        directories.sort()
        if SITE_PACKAGES in directories:
            yield pathlib.Path(current) / SITE_PACKAGES


def _runfiles_dir_sites() -> list[pathlib.Path]:
    """Return the site-packages directories below RUNFILES_DIR."""
    root = os.environ.get("RUNFILES_DIR", "")
    if not root or not pathlib.Path(root).is_dir():
        return []
    return list(_sites_below(pathlib.Path(root)))


def _manifest_targets(manifest: str) -> Iterator[pathlib.Path]:
    """Yield the absolute targets named by a runfiles manifest.

    Parameters
    ----------
    manifest : str
        Path of the runfiles manifest; an unreadable file yields nothing.

    Yields
    ------
    pathlib.Path
        Each absolute target path of the manifest.

    """
    try:
        lines = pathlib.Path(manifest).read_text(encoding="utf-8").splitlines()
    except OSError:
        return
    for line in lines:
        _, _, target = line.partition(" ")
        target = target.strip()
        if not target:
            continue
        path = pathlib.Path(target)
        if path.is_absolute():
            yield path


def _target_roots(path: pathlib.Path) -> Iterator[pathlib.Path]:
    """Yield the import roots one manifest target contributes.

    Parameters
    ----------
    path : pathlib.Path
        Absolute manifest target.

    Yields
    ------
    pathlib.Path
        The nearest site-packages ancestor, then any site-packages below it.

    """
    for parent in path.parents:
        if parent.name == SITE_PACKAGES:
            yield parent
            break
    if path.is_dir():
        yield from _sites_below(path)


def site_packages() -> list[pathlib.Path]:
    """Return every site-packages directory this tool's runfiles carry."""
    sites: list[pathlib.Path] = []
    manifest = os.environ.get("RUNFILES_MANIFEST_FILE", "")
    for site in _runfiles_dir_sites():
        if site not in sites:
            sites.append(site)
    if not manifest and not sites:
        return []
    candidates = (
        root for target in _manifest_targets(manifest) for root in _target_roots(target)
    )
    for path in candidates:
        if path.is_dir() and path not in sites:
            sites.append(path)
    return sites


def import_tool(module: str, attribute: str) -> Dynamic:
    """Import one attribute, wiring the pinned wheels in only when required.

    Parameters
    ----------
    module : str
        Dotted module name.
    attribute : str
        Attribute to fetch from the module.

    Returns
    -------
    Dynamic
        The requested attribute, which the pinned wheels leave untyped.

    """
    try:
        return getattr(__import__(module, fromlist=[attribute]), attribute)
    except ModuleNotFoundError:
        for site in reversed(site_packages()):
            sys.path.insert(0, str(site))
        return getattr(__import__(module, fromlist=[attribute]), attribute)
