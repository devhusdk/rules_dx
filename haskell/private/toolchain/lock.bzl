"""The Hackage repositories of a cabal.lock tag."""

load("//core:pins.bzl", "read_lock")
load("//core:repo.bzl", "hub_repo")
load(":cell_deps.bzl", "package_deps", "package_flags", "tool_labels")
load(":hackage_package.bzl", "hackage_package")
load(":packages.bzl", "by_name", "cabal_url", "components", "has_revision", "hub_build", "is_sha256", "repo_name")
load(":pins.bzl", "qualified_cells")

visibility(["//haskell/..."])

def pin_problems(lock):
    """Returns why a decoded dx lock that `lock_problems` accepts is not a cabal lock: one message per problem, empty when it is."""
    problems = []
    for package in lock["packages"]:
        name = package["name"]
        if len(package.get("archives", [])) != 1:
            problems.append("package {} has {} archives, expected 1".format(name, len(package.get("archives", []))))
        if has_revision(package):
            value = package["extra"]["cabal_revision"].get("sha256", "")
            if type(value) != "string" or not is_sha256(value):
                problems.append("package {} has cabal revision sha256 {}, expected 64 lowercase hex characters".format(name, repr(value)))
    return problems

def declare_packages(mctx, tag):
    """Declares the hub of one cabal.lock tag and the repository of each of its packages."""
    lock = read_lock(mctx, tag, pin_problems)
    cells = qualified_cells()
    for name, package in sorted(by_name(lock).items()):
        archive = package["archives"][0]
        revised = has_revision(package)
        hackage_package(
            name = repo_name(tag.name, name),
            components = components(package),
            deps = package_deps(tag.name, lock, package, cells),
            cabal_sha256 = package["extra"]["cabal_revision"]["sha256"] if revised else "",
            cabal_url = cabal_url(package) if revised else "",
            flags = package_flags(package, cells),
            package = name,
            setup_deps = package_deps(tag.name, lock, package, cells, "setup_deps"),
            sha256 = archive["sha256"],
            strip_prefix = archive.get("strip_prefix", ""),
            tools = tool_labels(tag.name, package, cells),
            unoptimized = tag.unoptimized,
            urls = archive["urls"],
            version = package["version"],
        )
    hub_repo(name = tag.name, files = {"BUILD.bazel": hub_build(tag.name, lock)})
