"""Pin helpers shared by the package-hub repository rules."""

load(":lock_repo.bzl", "lock_repo", "missing_lock_repo")
load(":module_tags.bzl", "unique_tags")

visibility(["//ansible/...", "//bicep/...", "//cli/...", "//core/...", "//csharp/...", "//d/...", "//elixir/...", "//fortran/...", "//haskell/...", "//lua/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//ruby/...", "//swift/...", "//terraform/...", "//zig/..."])

_HEX = "0123456789abcdef"

def is_sha256(value):
    """Returns whether value is a sha256 digest of 64 lowercase hex characters."""
    return type(value) == "string" and len(value) == 64 and all([c in _HEX for c in value.elems()])

def hub_name(hub, directory):
    """Returns the hub repository name of a pin set."""
    if not directory:
        return hub
    return hub + "_" + directory.replace("/", ".")

def lock_problems(lock):
    """Returns why a decoded dx lock cannot build a hub: one message per problem, empty when it can."""
    problems = []
    if type(lock) != "dict":
        return ["is not a JSON object"]
    if lock.get("schema") != 1:
        problems.append("has schema %r, not 1" % lock.get("schema"))
    packages = lock.get("packages")
    if type(packages) != "list":
        return problems + ["has no packages list"]
    return problems + _closure_problems(packages)

def _closure_problems(packages):
    """Returns the problems of one package list of a lock; deps resolve inside the list and each name appears once in it."""
    problems = []
    counts = {}
    for package in packages:
        if type(package) == "dict" and type(package.get("name")) == "string" and package["name"]:
            counts[package["name"]] = counts.get(package["name"], 0) + 1
    reported = {}
    for package in packages:
        if type(package) != "dict":
            problems.append("has a package that is not a JSON object")
            continue
        name = package.get("name", "")
        if type(name) != "string" or not name:
            problems.append("has a package without a name")
            continue
        if counts[name] > 1 and name not in reported:
            reported[name] = True
            problems.append("package %s appears %d times" % (name, counts[name]))
        if not package.get("version"):
            problems.append("package %s has no version" % name)
        for dep in package.get("deps", []):
            if dep not in counts:
                problems.append("package %s depends on %s, which is not in the lock" % (name, dep))
        for archive in package.get("archives", []):
            digest = archive.get("sha256", "")
            if not is_sha256(digest):
                problems.append("package %s has an archive without a 64 hex character sha256" % name)
            urls = archive.get("urls", [])
            if not urls or any([not url.startswith("https://") for url in urls]):
                problems.append("package %s has an archive without https urls" % name)
            if type(archive.get("strip_prefix", "")) != "string":
                problems.append("package %s has an archive whose strip_prefix is not a string" % name)
    return problems

LOCK_ATTRS = {
    "lock": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The dx lock file of the repository."),
    "name": attr.string(mandatory = True, doc = "The name of the repository."),
}

_PATCHES_ATTR = {
    "patches": attr.label_list(doc = "Patches applied in order with strip 1 to the unpacked packages. Each path starts with the name of a package in the lock."),
}

lock_tag = tag_class(attrs = LOCK_ATTRS)

def read_lock(mctx, tag, validate = None):
    """Returns the decoded lock of a `lock` tag; fails, naming the file, when it cannot build a hub."""
    lock = json.decode(mctx.read(tag.lock), default = None)
    if lock == None:
        fail("%s is not valid JSON; restore it, or delete it and run `dx update --apply` to write it again" % tag.lock)
    problems = lock_problems(lock)
    if not problems and validate:
        problems = validate(lock)
    if problems:
        fail("%s %s" % (tag.lock, "; ".join(problems)))
    return lock

def create_hubs(mctx, kind, create, direct = [], dev = []):
    """Creates the hubs of every `lock` tag with `create`, which returns the names the root module imports, and returns the extension metadata; `kind` names the hub in errors, `direct` and `dev` name what else the root module imports."""
    direct = list(direct)
    dev = list(dev)
    declared = {}
    unique_tags(mctx.modules, kind, "lock", lambda tag: tag.name)
    for module in mctx.modules:
        for tag in module.tags.lock:
            if tag.name in declared:
                first = declared[tag.name]
                fail("%s hub %r is declared by both %s and %s; found" % (kind, tag.name, first.module, module.name), first.tag, "and", tag)
            declared[tag.name] = struct(module = module.name, tag = tag)
            names = create(tag)
            if module.is_root:
                (dev if mctx.is_dev_dependency(tag) else direct).extend(names)
    return mctx.extension_metadata(
        reproducible = True,
        root_module_direct_deps = direct,
        root_module_direct_dev_deps = dev,
    )

def list_literal(items):
    """Returns the Starlark list literal of a list of strings."""
    return "[" + ", ".join(['"%s"' % item for item in items]) + "]"

def _lock_hub(mctx, kind, build_file, validate, files_root, attrs, strip_components):
    def create(tag):
        path = mctx.path(tag.lock)
        mctx.watch(path)
        if not path.exists:
            missing_lock_repo(name = tag.name, lock = "//%s:%s" % (tag.lock.package, tag.lock.name))
            return [tag.name]
        lock = read_lock(mctx, tag, validate)
        options = {name: getattr(tag, name) for name in attrs}
        lock_repo(
            name = tag.name,
            lock = json.encode(lock),
            builds = {package["name"]: build_file(package, **options) for package in lock["packages"]},
            files_root = files_root,
            patches = tag.patches,
            strip_components = strip_components,
        )
        return [tag.name]

    return create_hubs(mctx, kind, create)

def lock_extension(kind, build_file, validate = None, files_root = "", attrs = {}, strip_components = 0):
    """Returns the hub module extension that creates one repository per `lock` tag; `kind` names the hub in errors, the archives unpack into the folder `files_root` of each package, and `build_file` gets the value of each tag attribute in `attrs`. An archive without a strip_prefix drops `strip_components` leading folders."""
    return module_extension(
        implementation = lambda mctx: _lock_hub(mctx, kind, build_file, validate, files_root, attrs, strip_components),
        tag_classes = {"lock": tag_class(attrs = LOCK_ATTRS | _PATCHES_ATTR | attrs)},
    )
