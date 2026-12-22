"""Cabal lock helpers: package names, components, BUILD files and the hub of aliases."""

visibility(["//haskell/tests"])

_KWARGS = str(Label("//haskell/private:kwargs.bzl"))
_TRANSITION = str(Label("//haskell/private/toolchain:transition.bzl"))

_TOOLCHAINS = "@dx_haskell_toolchains//lib"

_DETERMINISTIC_MODULES = ["--ghc-option=-fobject-determinism"]

def cabal_url(package):
    """Returns the URL of the pinned .cabal revision of a lock package."""
    return "https://hackage.haskell.org/package/{}-{}/revision/{}.cabal".format(
        package["name"],
        package["version"],
        package["extra"]["cabal_revision"]["number"],
    )

def repo_name(hub, package):
    """Returns the repository name of one package."""
    return "{}_{}".format(hub, package)

def has_revision(package):
    """Returns whether a lock package carries a pinned cabal revision above 0."""
    return package.get("extra", {}).get("cabal_revision", {}).get("number", 0) > 0

def is_sha256(value):
    """Returns whether a value is 64 lowercase hex characters."""
    return len(value) == 64 and not value.lstrip("0123456789abcdef")

def by_name(lock):
    """Returns the packages of a lock by name."""
    return {package["name"]: package for package in lock["packages"]}

def components(package):
    """Returns the cabal components of a lock package."""
    return package.get("extra", {}).get("cabal_components", [])

def executables(package):
    """Returns the executable names of a package."""
    return [component[len("exe:"):] for component in components(package) if component.startswith("exe:")]

def sublibrary_target(package, sublibrary):
    """Returns the target name of one public sublibrary of a package."""
    return "{}-lib-{}".format(package, sublibrary)

def sublibraries(package):
    """Returns the sublibrary names of a package."""
    return [component[len("lib:"):] for component in components(package) if component.startswith("lib:")]

def dependency_label(hub, names, name):
    """Returns the label a package dependency points at: a lock package, else a GHC boot package."""
    name, _, sublibrary = name.partition(":")
    if name in names:
        target = sublibrary_target(name, sublibrary) if sublibrary else name
        return "@{}//:{}".format(repo_name(hub, name), target)
    return "{}:{}".format(_TOOLCHAINS, name)

def tool_labels(hub, package):
    """Returns the executable labels of the build-tool-depends of a package."""
    labels = []
    for tool in package.get("extra", {}).get("cabal_tools", []):
        name, _, exe = tool.partition(":")
        labels.append("@{}//:{}-exe-{}".format(repo_name(hub, name), name, exe))
    return sorted(labels)

def _identifier_char(char):
    return char.isalnum() or char in "-_"

def _words(text):
    words = []
    word = ""
    for char in text.elems():
        if _identifier_char(char):
            word += char
        else:
            if word:
                words.append(word)
            word = ""
    if word:
        words.append(word)
    return words

def _indent(line):
    return len(line) - len(line.lstrip(" \t"))

def _field_words(lines, fields):
    texts = []
    field = None
    for line in lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("--"):
            continue
        if field != None and _indent(line) > field:
            texts.append(stripped)
            continue
        field = None
        key, colon, value = stripped.partition(":")
        if colon and key.strip().lower() in fields:
            field = _indent(line)
            texts.append(value)
    return _words(" ".join(texts))

def cabal_libraries(text):
    """Returns the library stanzas of a .cabal file by name, "" for the main library."""
    stanzas = {}
    commons = {}
    current = None
    for line in text.splitlines():
        if line.strip() and _indent(line) == 0 and not line.startswith("--"):
            words = [word for word in line.replace("\t", " ").split(" ") if word]
            kind = words[0].lower()
            current = None
            if kind == "library":
                current = []
                stanzas[words[1] if len(words) > 1 else ""] = current
            elif kind == "common" and len(words) > 1:
                current = []
                commons[words[1]] = current
        elif current != None:
            current.append(line)
    named = [name for name in stanzas if name]
    libraries = {}
    for name, lines in stanzas.items():
        imported = [line for common in _field_words(lines, ["import"]) for line in commons.get(common, [])]
        depends = _field_words(lines, ["build-depends"])
        libraries[name] = {
            "deps": sorted([sibling for sibling in named if sibling != name and sibling in depends]),
            "empty": not _field_words(lines + imported, ["exposed-modules", "other-modules", "c-sources", "cxx-sources", "asm-sources", "cmm-sources"]),
        }
    return libraries

def _os_library(dep, os_library_cells):
    name = dep[len(_TOOLCHAINS) + 1:] if dep.startswith(_TOOLCHAINS + ":") else ""
    return name if name in os_library_cells else ""

def render_deps(deps, os_library_cells):
    """Returns the deps expression; a GHC library only some cells ship is selected on those cells."""
    expression = repr([dep for dep in deps if not _os_library(dep, os_library_cells)])
    for dep in deps:
        name = _os_library(dep, os_library_cells)
        if name:
            arms = {"{}:{}_platform".format(_TOOLCHAINS, cell): [dep] for cell in os_library_cells[name]}
            expression += " + select({})".format(repr(arms | {"//conditions:default": []}))
    return expression

def _target(kind, name, attrs, deps, tools, os_library_cells):
    attrs = attrs + ([
        "tools = " + repr(tools),
    ] if tools else []) + [
        'srcs = glob(["**"], exclude = ["BUILD.bazel", "REPO.bazel"])',
        "deps = " + render_deps(deps, os_library_cells),
        "target_compatible_with = haskell_compatible_with()",
        "ghc_mingw = ghc_mingw_on_windows()",
        "cabalopts = " + repr(_DETERMINISTIC_MODULES),
        "verbose = False",
    ]
    return "{}(\n    name = \"{}\",\n{}\n)\n".format(kind, name, "".join(["    {},\n".format(attr) for attr in attrs]).rstrip("\n"))

def _cabal_args(library):
    return ['cabal_args = ":empty_library"'] if library.get("empty") else []

def package_deps(hub, lock, package):
    """Returns the dependency labels of one package."""
    names = by_name(lock)
    return sorted([dependency_label(hub, names, dep) for dep in package.get("extra", {}).get("cabal_deps", [])])

def package_build(name, version, components, deps, tools, libraries, os_library_cells):
    """Returns the BUILD file of one package repository."""
    has_lib = "lib" in components
    sublibs = sorted([sub for sub in libraries if sub])
    lines = [
        'load("@rules_haskell//haskell:cabal.bzl", "haskell_cabal_args", "haskell_cabal_binary", "haskell_cabal_library")',
        'load("{}", "haskell_compatible_with")'.format(_KWARGS),
        'load("{}", "ghc_mingw_on_windows")'.format(_TRANSITION),
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ]
    if [library for library in libraries.values() if library["empty"]]:
        lines.append('haskell_cabal_args(\n    name = "empty_library",\n    is_empty = True,\n)\n')
    common = ['package_name = "{}"'.format(name), 'version = "{}"'.format(version), "haddock = False"]
    for sub in sublibs:
        sub_deps = deps + [":" + sublibrary_target(name, sibling) for sibling in libraries[sub]["deps"]]
        lines.append(_target("haskell_cabal_library", sublibrary_target(name, sub), common + ['sublibrary_name = "{}"'.format(sub)] + _cabal_args(libraries[sub]), sub_deps, tools, os_library_cells))
    if has_lib:
        lib_deps = deps + [":" + sublibrary_target(name, sibling) for sibling in libraries.get("", {}).get("deps", [])]
        lines.append(_target("haskell_cabal_library", name, common + _cabal_args(libraries.get("", {})), lib_deps, tools, os_library_cells))
    for exe in executables({"extra": {"cabal_components": components}}):
        exe_deps = deps + ([":" + name] if has_lib else []) + [":" + sublibrary_target(name, sub) for sub in sublibs]
        lines.append(_target("haskell_cabal_binary", "{}-exe-{}".format(name, exe), ['exe_name = "{}"'.format(exe)], exe_deps, tools, os_library_cells))
    return "\n".join(lines)

def hub_build(hub, lock):
    """Returns the hub BUILD file with one alias per package and per executable."""
    lines = ['package(default_visibility = ["//visibility:public"])', ""]
    for name, package in sorted(by_name(lock).items()):
        repo = repo_name(hub, name)
        if "lib" in components(package):
            lines.append('alias(name = "{name}", actual = "@{repo}//:{name}")\n'.format(name = name, repo = repo))
        for sub in sublibraries(package):
            target = sublibrary_target(name, sub)
            lines.append('alias(name = "{target}", actual = "@{repo}//:{target}")\n'.format(target = target, repo = repo))
        for exe in executables(package):
            target = "{}-exe-{}".format(name, exe)
            lines.append('alias(name = "{target}", actual = "@{repo}//:{target}")\n'.format(target = target, repo = repo))
    return "\n".join(lines)
