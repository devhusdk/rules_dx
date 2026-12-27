"""The Ruby gem hub: the repository of one `lock` tag."""

load("//core:pins.bzl", "read_lock")
load(":gems_repo.bzl", "ruby_gems")

visibility(["//ruby/tests"])

def native_gem_problems(gem, libs, options, gems):
    """Returns what is wrong with a `native_gem` tag for `gem` of a hub that holds `gems`."""
    problems = [] if gem in gems else ["the lock of the hub has no gem %r" % gem]
    if not libs and not options:
        problems.append("set libs or options")
    for option in options:
        if not option.startswith("--") or len(option.split(" ")) > 1:
            problems.append("option %r is not one word that starts with --" % option)
    return problems

def ruby_gems_repos(mctx, tag, gemfile, native_gems):
    """Creates the gem hub of one `lock` tag with its Gemfile at `gemfile` and the settings of its `native_gems`, and returns its name."""
    lock = read_lock(mctx, tag)
    gems = [package["name"] for package in lock["packages"]]
    for native_gem in native_gems:
        problems = native_gem_problems(native_gem.gem, native_gem.libs, native_gem.options, gems)
        if problems:
            fail("; ".join(problems) + "; found", native_gem)
    ruby_gems(
        name = tag.name,
        gemfile = gemfile,
        lock = json.encode(lock),
        native_gems = json.encode({
            native_gem.gem: {
                "libs": {name: str(label) for name, label in native_gem.libs.items()},
                "options": native_gem.options,
            }
            for native_gem in native_gems
        }),
    )
    return tag.name
