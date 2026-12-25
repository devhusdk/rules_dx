"""Pin helpers shared by the package-hub repository rules."""

load(":lock_repo.bzl", "lock_repo")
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
    problems.extend(_closure_problems(packages, ""))
    for group, closure in lock.get("groups", {}).items():
        if type(closure) != "list":
            problems.append("group %s has no packages list" % group)
            continue
        problems.extend(_closure_problems(closure, "group %s " % group))
    return problems

def _closure_problems(packages, where):
    """Returns the problems of one package list of a lock; deps resolve inside the list and each name appears once in it."""
    problems = []
    counts = {}
    for package in packages:
        if type(package) == "dict" and type(package.get("name")) == "string" and package["name"]:
            counts[package["name"]] = counts.get(package["name"], 0) + 1
    reported = {}
    for package in packages:
        if type(package) != "dict":
            problems.append("%shas a package that is not a JSON object" % where)
            continue
        name = package.get("name", "")
        if type(name) != "string" or not name:
            problems.append("%shas a package without a name" % where)
            continue
        if counts[name] > 1 and name not in reported:
            reported[name] = True
            problems.append("%spackage %s appears %d times" % (where, name, counts[name]))
        if not package.get("version"):
            problems.append("%spackage %s has no version" % (where, name))
        for dep in package.get("deps", []):
            if dep not in counts:
                problems.append("%spackage %s depends on %s, which is not in the lock" % (where, name, dep))
        for archive in package.get("archives", []):
            digest = archive.get("sha256", "")
            if not is_sha256(digest):
                problems.append("%spackage %s has an archive without a 64 hex character sha256" % (where, name))
            urls = archive.get("urls", [])
            if not urls or any([not url.startswith("https://") for url in urls]):
                problems.append("%spackage %s has an archive without https urls" % (where, name))
            if type(archive.get("strip_prefix", "")) != "string":
                problems.append("%spackage %s has an archive whose strip_prefix is not a string" % (where, name))
    return problems

LOCK_ATTRS = {
    "lock": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The dx lock file of the repository."),
    "name": attr.string(mandatory = True, doc = "The name of the repository."),
}

lock_tag = tag_class(attrs = LOCK_ATTRS)

def read_lock(mctx, tag, validate = None):
    """Returns the decoded lock of a `lock` tag; fails, naming the file, when it cannot build a hub."""
    lock = json.decode(mctx.read(tag.lock))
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

def _lock_hub(mctx, kind, build_file, validate):
    def create(tag):
        lock = read_lock(mctx, tag, validate)
        lock_repo(
            name = tag.name,
            lock = json.encode(lock),
            builds = {package["name"]: build_file(package) for package in lock["packages"]},
        )
        return [tag.name]

    return create_hubs(mctx, kind, create)

def lock_extension(kind, build_file, validate = None):
    """Returns the hub module extension that creates one repository per `lock` tag; `kind` names the hub in errors."""
    return module_extension(
        implementation = lambda mctx: _lock_hub(mctx, kind, build_file, validate),
        tag_classes = {"lock": lock_tag},
    )
