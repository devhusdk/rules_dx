"""Cabal lock helpers: package names, components, BUILD files and the hub of aliases."""

load("//core:cells.bzl", "compat_cases")
load("//core/modules:platforms.bzl", "EMULATED_BY")

visibility(["//haskell/tests"])

_KWARGS = str(Label("//haskell/private:kwargs.bzl"))
_TRANSITION = str(Label("//haskell/private/toolchain:transition.bzl"))

_FASTBUILD = str(Label("//haskell/private/toolchain:fastbuild"))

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

def _locked_cell(cell):
    return EMULATED_BY.get(cell, cell)

def planned_cells(package, cells):
    """Returns the cells a lock package is planned for; the lock names them only when they are not all the cells."""
    planned = package.get("extra", {}).get("cabal_platforms", cells)
    return [cell for cell in cells if _locked_cell(cell) in planned]

def _cell_names(package, field, cell):
    extra = package.get("extra", {})
    return extra.get("cabal_" + field, []) + extra.get("cabal_platform_" + field, {}).get(_locked_cell(cell), [])

def _dependency_label(hub, names, name, cell, cells):
    name, _, sublibrary = name.partition(":")
    if name in names and cell in planned_cells(names[name], cells):
        target = sublibrary_target(name, sublibrary) if sublibrary else name
        return "@{}//:{}".format(repo_name(hub, name), target)
    return "{}:{}".format(_TOOLCHAINS, name)

def _tool_label(hub, tool):
    name, _, exe = tool.partition(":")
    return "@{}//:{}-exe-{}".format(repo_name(hub, name), name, exe)

def tool_labels(hub, package, cells):
    """Returns the executable labels of the build-tool-depends of a package on each cell it is planned for."""
    return {
        cell: sorted([_tool_label(hub, tool) for tool in _cell_names(package, "tools", cell)])
        for cell in planned_cells(package, cells)
    }

def package_flags(package, cells):
    """Returns the Cabal flags of a package that differ from its defaults on each cell it is planned for."""
    return {cell: _cell_names(package, "flags", cell) for cell in planned_cells(package, cells)}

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

def _with_imports(lines, commons):
    return [lines] + [block for common in _field_words(lines, ["import"]) for block in commons.get(common, [])]

def _stanza_words(blocks, fields):
    return [word for lines in blocks for word in _field_words(lines, fields)]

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
    common_blocks = {}
    for name, lines in commons.items():
        common_blocks[name] = _with_imports(lines, common_blocks)
    libraries = {}
    for name, lines in stanzas.items():
        blocks = _with_imports(lines, common_blocks)
        depends = _stanza_words(blocks, ["build-depends"])
        libraries[name] = {
            "deps": sorted([sibling for sibling in named if sibling != name and sibling in depends]),
            "empty": not _stanza_words(blocks, ["exposed-modules", "other-modules", "c-sources", "cxx-sources", "asm-sources", "cmm-sources"]),
        }
    return libraries

def _platform_setting(cell):
    return "{}:{}_platform".format(_TOOLCHAINS, cell)

def render_labels(labels):
    """Returns the expression of the labels of each cell: a list of those all cells share, and a select of the others."""
    shared = [label for label in labels.values()[0] if not [other for other in labels.values() if label not in other]]
    others = {cell: [label for label in own if label not in shared] for cell, own in labels.items()}
    if not any(others.values()):
        return repr(shared)
    return "{} + select({})".format(repr(shared), repr({_platform_setting(cell): own for cell, own in others.items() if own} | {"//conditions:default": []}))

def _cabalopts(unoptimized):
    if not unoptimized:
        return repr(_DETERMINISTIC_MODULES)
    return "{} + select({})".format(repr(_DETERMINISTIC_MODULES), repr({_FASTBUILD: ["--ghc-option=-O0"], "//conditions:default": []}))

def _target(kind, name, attrs, siblings, deps, tools, flags, setup_deps, unoptimized):
    attrs = attrs + ["{} = {}".format(attr, render_labels(value)) for attr, value in [("flags", flags), ("setup_deps", setup_deps)] if any(value.values())] + [
        "tools = " + render_labels(tools),
        'srcs = glob(["**"], exclude = ["BUILD.bazel", "REPO.bazel"])',
        "deps = " + render_labels({cell: labels + [":" + sibling for sibling in siblings] for cell, labels in deps.items()}),
        "target_compatible_with = haskell_compatible_with() + select({})".format(repr(compat_cases([_platform_setting(cell) for cell in deps], "haskell"))),
        "ghc_mingw = ghc_mingw_on_windows()",
        "cabalopts = " + _cabalopts(unoptimized),
        "verbose = False",
    ]
    return "{}(\n    name = \"{}\",\n{}\n)\n".format(kind, name, "".join(["    {},\n".format(attr) for attr in attrs]).rstrip("\n"))

def _cabal_args(library):
    return ['cabal_args = ":empty_library"'] if library.get("empty") else []

def package_deps(hub, lock, package, cells, field = "deps"):
    """Returns the labels of one dependency field of a package on each cell it is planned for: lock packages, else GHC boot packages."""
    names = by_name(lock)
    return {
        cell: sorted([_dependency_label(hub, names, name, cell, cells) for name in _cell_names(package, field, cell)])
        for cell in planned_cells(package, cells)
    }

def package_build(name, version, components, deps, tools, libraries, flags = {}, setup_deps = {}, unoptimized = False):
    """Returns the BUILD file of one package repository, whose deps, tools, flags and setup deps are those of each cell the package is planned for; an unoptimized package compiles with -O0 in fastbuild."""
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
        siblings = [sublibrary_target(name, sibling) for sibling in libraries[sub]["deps"]]
        lines.append(_target("haskell_cabal_library", sublibrary_target(name, sub), common + ['sublibrary_name = "{}"'.format(sub)] + _cabal_args(libraries[sub]), siblings, deps, tools, flags, setup_deps, unoptimized))
    if has_lib:
        siblings = [sublibrary_target(name, sibling) for sibling in libraries.get("", {}).get("deps", [])]
        lines.append(_target("haskell_cabal_library", name, common + _cabal_args(libraries.get("", {})), siblings, deps, tools, flags, setup_deps, unoptimized))
    for exe in executables({"extra": {"cabal_components": components}}):
        siblings = ([name] if has_lib else []) + [sublibrary_target(name, sub) for sub in sublibs]
        lines.append(_target("haskell_cabal_binary", "{}-exe-{}".format(name, exe), ['exe_name = "{}"'.format(exe)], siblings, deps, tools, flags, setup_deps, unoptimized))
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
