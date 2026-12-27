"""The one rule for the tags of a module extension: the root module's tags count, a repeated tag is an error that names both, and a dependency's tag never fails or changes the root build. Only `merged_list` reads lists of dependencies."""

visibility("//...")

def repeated_tags(extension, name, tags, key = lambda tag: ""):
    """Returns the arguments of a `fail` call that shows the file and line of the first two tags with one `key`, or []."""
    seen = {}
    for tag in tags:
        value = key(tag)
        if value in seen:
            what = " for {}".format(value) if value else ""
            return ["{}.{} may appear only once{}; found".format(extension, name, what), seen[value], "and", tag]
        seen[value] = tag
    return []

def root_tags(modules, name):
    """Returns the `name` tags of the root module."""
    return [tag for module in modules if module.is_root for tag in getattr(module.tags, name)]

def unique_tags(modules, extension, name, key):
    """Returns the `name` tags of the root module; fails when two have one `key`."""
    tags = root_tags(modules, name)
    repeated = repeated_tags(extension, name, tags, key)
    if repeated:
        fail(*repeated)
    return tags

def _module_tags(modules, name, owner):
    return [tag for module in modules if module.name == owner for tag in getattr(module.tags, name)]

def hub_annotations(modules, extension):
    """Returns the `annotation` tags by package of each `lock` tag's hub, by hub name: the root module's, and for a hub of a dependency also that module's own."""
    root = {tag.package: tag for tag in unique_tags(modules, extension, "annotation", lambda tag: tag.package)}
    return {
        lock.name: {tag.package: tag for tag in module.tags.annotation} | root
        for module in modules
        for lock in module.tags.lock
    }

def unlocked_annotation(modules, extension, packages):
    """Returns the arguments of a `fail` call that shows the root module's first `annotation` tag whose package is not in `packages`, or []."""
    for tag in root_tags(modules, "annotation"):
        if tag.package not in packages:
            return ["{}.annotation names {}, which no {} lock holds; found".format(extension, tag.package, extension), tag]
    return []

def owner_tags(modules, extension, name, owner, key):
    """Returns the `name` tags of the module `owner`, the only one that may set them; fails when the root is another module that has one, or when two have one `key`."""
    owned = _module_tags(modules, name, owner)
    foreign = [tag for module in modules if module.is_root and module.name != owner for tag in getattr(module.tags, name)]
    if foreign:
        fail("{}.{} is only for {}; found".format(extension, name, owner), foreign[0])
    repeated = repeated_tags(extension, name, owned, key)
    if repeated:
        fail(*repeated)
    return owned

def only_tag(modules, extension, name, owner = None):
    """Returns the root module's one `name` tag, else the one of the module `owner`, which ships the default, else None; fails when there are two."""
    tags = root_tags(modules, name) or _module_tags(modules, name, owner)
    repeated = repeated_tags(extension, name, tags)
    if repeated:
        fail(*repeated)
    return tags[0] if tags else None

def merged_list(modules, name, attribute, allowed):
    """Returns each value of a list attribute of every module's `name` tags once; a dependency's value outside `allowed` is ignored."""
    values = {}
    for module in modules:
        for tag in getattr(module.tags, name):
            values |= {value: True for value in getattr(tag, attribute) if module.is_root or value in allowed}
    return values.keys()
