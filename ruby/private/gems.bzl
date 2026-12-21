"""The Ruby gem hub: the repository of one `lock` tag."""

load("//core:pins.bzl", "lock_problems")
load(":gems_repo.bzl", "ruby_gems")

visibility("private")

def ruby_gems_repos(mctx, tag, gemfile):
    """Creates the gem hub of one `lock` tag with its Gemfile at `gemfile` and returns its name."""
    text = mctx.read(tag.lock)
    problems = lock_problems(json.decode(text))
    if problems:
        fail("%s %s" % (tag.lock, "; ".join(problems)))
    ruby_gems(name = tag.name, gemfile = gemfile, lock = text)
    return tag.name
