"""The Ruby gem hub: the repository of one `lock` tag."""

load("//core:pins.bzl", "read_lock")
load(":gems_repo.bzl", "ruby_gems")

visibility("private")

def ruby_gems_repos(mctx, tag, gemfile):
    """Creates the gem hub of one `lock` tag with its Gemfile at `gemfile` and returns its name."""
    ruby_gems(name = tag.name, gemfile = gemfile, lock = json.encode(read_lock(mctx, tag)))
    return tag.name
