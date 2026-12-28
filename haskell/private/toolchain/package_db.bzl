"""Conversion of a GHC package database into haskell_import targets."""

visibility(["//haskell/tests"])

_LIST_FIELDS = {
    "depends": "depends",
    "dynamic-library-dirs": "dynamic_library_dirs",
    "extra-libraries": "extra_libraries",
    "hs-libraries": "hs_libraries",
    "include-dirs": "include_dirs",
    "ld-options": "ld_options",
    "library-dirs": "library_dirs",
}

_TEXT_FIELDS = {
    "id": "id",
    "name": "name",
    "version": "version",
}

_PATH_ROOTS = ["${pkgroot}", "$topdir"]

_IMPORT = """haskell_import(
    name = "{name}",
    id = "{id}",
    deps = {deps},
    hdrs = {hdrs},
    includes = {includes},
    linkopts = {linkopts},
    shared_libraries = {shared_libraries},
    static_libraries = {static_libraries},
    static_profiling_libraries = {static_profiling_libraries},
    version = "{version}",
    visibility = ["//visibility:public"],
)
"""

def _words(text):
    return [word for word in text.replace("\n", " ").replace("\t", " ").replace("\r", " ").split(" ") if word]

def package_conf(text):
    """Returns the fields of one package .conf text that name, locate and link the package."""
    lines = []
    for line in text.split("\n"):
        if line.startswith(" "):
            lines[-1] = lines[-1] + "\n" + line
        elif line.strip():
            lines.append(line)
    fields = {field: [] for field in _LIST_FIELDS.values()}
    for line in lines:
        key, _, value = line.partition(":")
        if key in _LIST_FIELDS:
            fields[_LIST_FIELDS[key]] += [word.strip("\"") if key == "ld-options" else word for word in _words(value)]
        elif key in _TEXT_FIELDS:
            fields[_TEXT_FIELDS[key]] = value.strip()
    return struct(**fields)

def boot_packages(packages):
    """Returns the version and the dependency names of each package of a GHC package database, by name."""
    names = {package.id: package.name for package in packages}
    return {
        package.name: {"depends": sorted([names[id] for id in package.depends]), "version": package.version}
        for package in packages
    }

def bindist_path(path, libdir):
    """Returns the repository path a package database path names, or None when it leaves the repository."""
    path = path.strip("\"").replace("\\", "/")
    roots = [root for root in _PATH_ROOTS if path.startswith(root)]
    if not roots:
        return None
    parts = []
    for part in (libdir + path[len(roots[0]):]).split("/"):
        if part == "..":
            if not parts:
                return None
            parts.pop()
        elif part and part != ".":
            parts.append(part)
    return "/".join(parts)

def glob_matches(pattern, name):
    """Returns whether a file name matches a glob pattern whose only wildcard is `*`."""
    pieces = pattern.split("*")
    if len(pieces) == 1:
        return name == pattern
    head, tail = pieces[0], pieces[-1]
    if len(name) < len(head) + len(tail) or not name.startswith(head) or not name.endswith(tail):
        return False
    position = len(head)
    end = len(name) - len(tail)
    for piece in pieces[1:-1]:
        found = name.find(piece, position, end)
        if found < 0:
            return False
        position = found + len(piece)
    return True

def hs_library_patterns(package, library, dynamic = False, profiling = False):
    """Returns the file name globs of one hs-libraries entry of a package."""
    if library.startswith("C"):
        name = library[1:] if dynamic else library
        dynamic_suffix = ""
    elif library.startswith("HS"):
        name = library
        dynamic_suffix = "-ghc*"
    else:
        fail("hs-library {} of package {} starts with neither HS nor C".format(library, package))
    configs = ["_p"] if profiling else [""]
    if package == "rts":
        configs = [prefix + config for config in configs for prefix in ["", "_thr", "_debug", "_thr_debug"]]
    names = [name + config + (dynamic_suffix if dynamic else "") for config in configs]
    extensions = ["so", "so.*", "dylib", "dll"] if dynamic else ["a"]
    return ["lib{}.{}".format(name, extension) for name in names for extension in extensions]

def _bindist_dir(path, libdir):
    resolved = bindist_path(path, libdir)
    if resolved == None:
        fail("GHC package database points outside the bindist: " + path)
    return resolved

def package_dirs(packages, libdir):
    """Returns the repository paths of the header dirs and of the library dirs the packages name."""
    headers = {_bindist_dir(path, libdir): True for package in packages for path in package.include_dirs}
    libraries = {_bindist_dir(path, libdir): True for package in packages for path in package.library_dirs + package.dynamic_library_dirs}
    return sorted(headers.keys()), sorted(libraries.keys())

def _libraries(package, dirs, libdir, files, dynamic = False, profiling = False):
    return [
        directory + "/" + name
        for library in package.hs_libraries
        for pattern in hs_library_patterns(package.name, library, dynamic, profiling)
        for directory in [_bindist_dir(path, libdir) for path in dirs]
        for name in files.get(directory, [])
        if glob_matches(pattern, name)
    ]

def exec_path(path):
    """Returns the BUILD expression for the exec path of a file of the repository, which leaves out the repository's name so that equal toolchains have equal files."""
    return "\"external/\" + repo_name() + {}".format(repr("/" + path))

def package_imports(packages, libdir, headers, files):
    """Returns the haskell_import BUILD text and library names of packages whose header and library dirs map to their sorted files."""
    imports = []
    for package in packages:
        dynamic_dirs = {path: True for path in package.dynamic_library_dirs + package.library_dirs}.keys()
        include_dirs = [_bindist_dir(path, libdir) for path in package.include_dirs]
        imports.append(_IMPORT.format(
            name = package.name,
            id = package.id,
            deps = repr(package.depends),
            hdrs = repr([directory + "/" + header for directory in include_dirs for header in headers.get(directory, [])]),
            includes = "[{}]".format(", ".join([exec_path(directory) for directory in include_dirs])),
            linkopts = repr(package.ld_options + ["-l" + library for library in package.extra_libraries]),
            shared_libraries = repr(_libraries(package, dynamic_dirs, libdir, files, dynamic = True)),
            static_libraries = repr(_libraries(package, package.library_dirs, libdir, files)),
            static_profiling_libraries = repr(_libraries(package, package.library_dirs, libdir, files, profiling = True)),
            version = package.version,
        ))
    aliases = ["alias(name = \"{}\", actual = \"{}\")".format(package.id, package.name) for package in packages if package.id != package.name]
    return struct(build = "\n".join(imports + aliases), libraries = [package.name for package in packages])
