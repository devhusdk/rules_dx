"""Finds the tests of a Python file that nothing can run when the file runs as a script."""

import ast
import builtins
from collections import Counter
from collections.abc import Iterator

type _Function = ast.FunctionDef | ast.AsyncFunctionDef
type _Definition = _Function | ast.ClassDef

_FUNCTION = (ast.FunctionDef, ast.AsyncFunctionDef)
_DEFINITION = (*_FUNCTION, ast.ClassDef)
_LOOKUPS = frozenset({"dir", "eval", "exec", "globals", "locals", "vars"})


def _definitions(module: ast.Module) -> Iterator[_Definition]:
    """Yield the functions and classes the module itself binds, also those in an if, try, with or loop."""
    pending: list[ast.AST] = [module]
    while pending:
        node = pending.pop()
        if isinstance(node, _DEFINITION):
            yield node
        elif not isinstance(node, ast.expr):
            pending.extend(ast.iter_child_nodes(node))


def _methods(node: _Definition) -> list[_Function]:
    """Return the methods of a class, and nothing for a function."""
    if not isinstance(node, ast.ClassDef):
        return []
    return [item for item in node.body if isinstance(item, _FUNCTION)]


def _is_test(node: _Definition) -> bool:
    """Return whether pytest or unittest would collect node."""
    if isinstance(node, _FUNCTION):
        return node.name.startswith("test_")
    return any(ast.unparse(base).endswith("TestCase") for base in node.bases) or (
        node.name.startswith("Test")
        and any(method.name.startswith("test_") for method in _methods(node))
    )


def _loaded_names(node: ast.AST) -> Counter[str]:
    """Count the names that the code in node reads."""
    return Counter(
        item.id
        for item in ast.walk(node)
        if isinstance(item, ast.Name) and isinstance(item.ctx, ast.Load)
    )


def _is_main_guard(node: ast.AST) -> bool:
    """Return whether node compares __name__ with "__main__"."""
    return isinstance(node, ast.Compare) and {
        ast.unparse(node.left),
        *map(ast.unparse, node.comparators),
    } == {"__name__", "'__main__'"}


def _running_code(module: ast.Module, unused: list[_Definition]) -> Iterator[ast.AST]:
    """Yield every node outside the unused tests and the main guard's condition."""
    pending: list[ast.AST] = [module]
    while pending:
        node = pending.pop()
        if isinstance(node, ast.ClassDef) and node in unused:
            pending.extend(node.keywords)
        elif node not in unused and not _is_main_guard(node):
            yield node
            pending.extend(ast.iter_child_nodes(node))


def _is_decorated(test: _Definition) -> bool:
    """Return whether a decorator that is not a builtin gets the test or one of its methods."""
    return any(
        not _loaded_names(decorator).keys() <= vars(builtins).keys()
        for node in (test, *_methods(test))
        for decorator in node.decorator_list
    )


def _imported_names(module: ast.Module) -> set[str]:
    """Return the names the imports of module bind, with "*" for a star import."""
    return {
        alias.name.partition(".")[0] if alias.asname is None else alias.asname
        for node in ast.walk(module)
        if isinstance(node, (ast.Import, ast.ImportFrom))
        for alias in node.names
    }


def _can_find_tests(node: ast.AST, imported: set[str]) -> bool:
    """Return whether node uses an import, a namespace lookup or a double-underscore name, any of which may find tests by itself."""
    if isinstance(node, ast.Name):
        name = node.id
        if isinstance(node.ctx, ast.Load) and (
            name in imported
            or name in _LOOKUPS
            or ("*" in imported and not hasattr(builtins, name))
        ):
            return True
    elif isinstance(node, ast.Attribute):
        name = node.attr
    elif isinstance(node, _FUNCTION):
        name = node.name
    else:
        return False
    return name.startswith("__") and name.endswith("__")


def unrun_tests(source: bytes) -> list[str]:
    """Return the tests in source that nothing names, when the code around them has no other way to find them."""
    module = ast.parse(source)
    named = _loaded_names(module)
    tests: dict[str, list[_Definition]] = {}
    for node in _definitions(module):
        if _is_test(node):
            named -= Counter({node.name: _loaded_names(node)[node.name]})
            tests.setdefault(node.name, []).append(node)
    unused = [node for name in tests if not named[name] for node in tests[name]]
    imported = _imported_names(module)
    if any(map(_is_decorated, unused)) or any(
        _can_find_tests(node, imported) for node in _running_code(module, unused)
    ):
        return []
    return list(
        dict.fromkeys(node.name for node in sorted(unused, key=lambda n: n.lineno))
    )
