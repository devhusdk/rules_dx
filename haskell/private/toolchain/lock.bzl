"""The Hackage repositories of a cabal.lock tag."""

load("//core:pins.bzl", "lock_problems")
load("//core:repo.bzl", "hub_repo")
load(":hackage_package.bzl", "hackage_package")
load(":packages.bzl", "by_name", "cabal_url", "components", "has_revision", "hub_build", "is_sha256", "package_deps", "repo_name", "tool_labels")
load(":pins.bzl", "OS_LIBRARY_CELLS")

visibility(["//haskell/..."])

def pin_problems(lock):
    """Returns one message per malformed lock package."""
    problems = lock_problems(lock)
    for package in lock.get("packages", []):
        name = package.get("name", "")
        if len(package.get("archives", [])) != 1:
            problems.append("package {} has {} archives, expected 1".format(name, len(package.get("archives", []))))
        if has_revision(package):
            value = package["extra"]["cabal_revision"].get("sha256", "")
            if type(value) != "string" or not is_sha256(value):
                problems.append("package {} has cabal revision sha256 {}, expected 64 lowercase hex characters".format(name, repr(value)))
    return problems

def declare_packages(mctx, tag):
    """Declares the repositories of one cabal.lock tag."""
    lock = json.decode(mctx.read(tag.lock))
    problems = pin_problems(lock)
    if problems:
        fail("{}: {}".format(tag.lock, "; ".join(problems)))
    created = [tag.name]
    for name, package in sorted(by_name(lock).items()):
        archive = package["archives"][0]
        revised = has_revision(package)
        hackage_package(
            name = repo_name(tag.name, name),
            components = components(package),
            deps = package_deps(tag.name, lock, package),
            cabal_sha256 = package["extra"]["cabal_revision"]["sha256"] if revised else "",
            cabal_url = cabal_url(package) if revised else "",
            os_library_cells = OS_LIBRARY_CELLS,
            package = name,
            sha256 = archive["sha256"],
            strip_prefix = archive.get("strip_prefix", ""),
            tools = tool_labels(tag.name, package),
            urls = archive["urls"],
            version = package["version"],
        )
        created.append(repo_name(tag.name, name))
    hub_repo(name = tag.name, files = {"BUILD.bazel": hub_build(tag.name, lock)})
    return created
