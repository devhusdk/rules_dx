# Copyright 2026 devhusdk
"""check-jsonschema entry point."""

import importlib
import json
import pathlib
import sys
import urllib.parse
from collections.abc import Callable, Mapping
from typing import Never

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import Dynamic, import_tool

REF_MAP_FLAG = "--dx-ref-map"


def pop_ref_map(argv: list[str]) -> str | None:
    """Remove `--dx-ref-map FILE` (or `=FILE`) from argv and return the map path.

    Parameters
    ----------
    argv : list[str]
        Arguments, edited in place.

    Returns
    -------
    str | None
        The map path, or None when the flag is absent.

    """
    path = None
    rest = []
    items = iter(argv)
    for item in items:
        if item == REF_MAP_FLAG:
            path = next(items, None)
            if path is None:
                sys.exit("check_jsonschema: " + REF_MAP_FLAG + " needs a file")
        elif item.startswith(REF_MAP_FLAG + "="):
            path = item.split("=", 1)[1]
        else:
            rest.append(item)
    argv[:] = rest
    return path


def load_ref_map(path: str) -> dict[str, str]:
    """Read the URI to file map.

    Parameters
    ----------
    path : str
        JSON file holding an object of URI to file path.

    Returns
    -------
    dict[str, str]
        The map with every key and value as text.

    """
    mapping = json.loads(pathlib.Path(path).read_text(encoding="utf-8"))
    if not isinstance(mapping, dict):
        sys.exit("check_jsonschema: " + path + " must hold a JSON object")
    return {str(uri): str(target) for uri, target in mapping.items()}


def _retrieve_factory(
    mapping: Mapping[str, str], original: Callable[..., Dynamic]
) -> Callable[..., Callable[[str], Dynamic]]:
    """Return a create_retrieve_callable that serves mapped URIs from disk.

    Parameters
    ----------
    mapping : Mapping[str, str]
        URI to file map.
    original : Callable[..., Dynamic]
        The tool's own create_retrieve_callable, used for unmapped relative URIs.

    Returns
    -------
    Callable[..., Callable[[str], Dynamic]]
        Replacement for create_retrieve_callable.

    """
    resource = import_tool("referencing", "Resource")
    unretrievable = import_tool("referencing.exceptions", "Unretrievable")
    draft = import_tool("referencing.jsonschema", "DRAFT202012")

    def create_retrieve_callable(
        parser_set: object,
        retrieval_uri: str | None,
        id_attribute: str | None,
        disable_cache: object,
    ) -> Callable[[str], Dynamic]:
        """Build the retrieve callable for one schema."""
        fallback = original(parser_set, retrieval_uri, id_attribute, disable_cache)
        base = id_attribute if id_attribute is not None else retrieval_uri

        def retrieve(uri: str) -> Dynamic:
            """Return the resource for one URI."""
            full = uri
            if base is not None and urllib.parse.urlsplit(uri).scheme == "":
                full = urllib.parse.urljoin(base, uri)
            key = full.split("#", 1)[0]
            if key in mapping:
                contents = json.loads(
                    pathlib.Path(mapping[key]).read_text(encoding="utf-8")
                )
                return resource.from_contents(contents, default_specification=draft)
            if urllib.parse.urlsplit(full).scheme in ("http", "https"):
                raise unretrievable(full)
            return fallback(uri)

        return retrieve

    return create_retrieve_callable


def install_offline_retrieval(mapping: Mapping[str, str]) -> None:
    """Serve mapped URIs from disk and refuse every other http(s) URI.

    Parameters
    ----------
    mapping : Mapping[str, str]
        URI to file map.

    """
    resolver = "check_jsonschema.schema_loader.resolver"
    original = import_tool(resolver, "create_retrieve_callable")
    importlib.import_module(resolver).__dict__.update(
        create_retrieve_callable=_retrieve_factory(mapping, original)
    )
    block_network()


def block_network() -> None:
    """Make `requests` refuse to connect."""
    connection_error = import_tool("requests.exceptions", "ConnectionError")
    adapter = import_tool("requests.adapters", "HTTPAdapter")

    def refuse(
        _self: object, request: Dynamic, *_args: object, **_kwargs: object
    ) -> Never:
        """Raise instead of sending the request."""
        raise connection_error("dx runs check-jsonschema offline: " + str(request.url))

    adapter.send = refuse


def main() -> int:
    """Run the tool with offline reference retrieval.

    Returns
    -------
    int
        The tool's exit code.

    """
    map_path = pop_ref_map(sys.argv)
    tool = import_tool("check_jsonschema", "main")
    if map_path is not None:
        install_offline_retrieval(load_ref_map(map_path))
    return int(tool())


if __name__ == "__main__":
    sys.exit(main())
