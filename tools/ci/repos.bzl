"""Snapshots of the sources of this module that tests read instead of the checkout."""

visibility("private")

_MAX_DIRS = 1000000

SNAP_SUFFIX = ".snap"

_SKIPPED_NAMES = [".cache", ".direnv", ".git", ".opencode", ".ruff_cache", ".tmp", "__pycache__", "node_modules", "target"]

def ignored_patterns(repo_bazel):
    """Returns the patterns of the one ignore_directories call of a REPO.bazel text, split at each slash."""
    before, call, rest = repo_bazel.partition("ignore_directories([")
    listed, end, after = rest.partition("])")
    if not call or not end or "ignore_directories" in before + after:
        fail("REPO.bazel needs one ignore_directories call with one list")
    patterns = [pattern.split("/") for pattern in json.decode("[" + listed.strip().removesuffix(",") + "]")]
    for pattern in patterns:
        if "**" in pattern[1:] or [name for name in pattern if name.count("*") > 1 and name != "**" or "?" in name]:
            fail("REPO.bazel pattern {} needs more than a leading ** and one * in a name".format("/".join(pattern)))
    return patterns

def dx_ignored(gitignore):
    """Returns the root-relative paths between the dx markers of a .gitignore text."""
    block = gitignore.partition("# dx:begin\n")[2].partition("# dx:end")[0]
    return {line.removeprefix("/"): True for line in block.splitlines()}

def _matches(pattern, names):
    if pattern[0] == "**":
        pattern = pattern[1:]
        names = names[-len(pattern):]
    if len(pattern) != len(names):
        return False
    for wanted, name in zip(pattern, names):
        start, star, end = wanted.partition("*")
        if name != wanted and not (star and len(name) >= len(start + end) and name.startswith(start) and name.endswith(end)):
            return False
    return True

def skipped(path, entry, ignored):
    """True when the walk leaves out the entry at the root-relative path."""

    if entry.name in _SKIPPED_NAMES or (path == entry.name and entry.name.startswith("bazel-")):
        return True
    return entry.is_dir and (entry.is_link or any([_matches(pattern, path.split("/")) for pattern in ignored]))

def walk(ignored, readdir, roots = [""]):
    """Returns the directories listed and the files found under the roots, as sorted root-relative paths."""
    directories = []
    found = []
    pending = list(roots)
    for _ in range(_MAX_DIRS):
        if not pending:
            break
        directory = pending.pop()
        directories.append(directory)
        for entry in readdir(directory):
            path = directory + "/" + entry.name if directory else entry.name
            if skipped(path, entry, ignored):
                continue
            if entry.is_dir:
                pending.append(path)
            else:
                found.append(path)
    if pending:
        fail("more than {} directories under the root".format(_MAX_DIRS))
    return struct(directories = sorted(directories), files = sorted(found))

def _starlark(name):
    return name == "BUILD" or name == "BUILD.bazel" or name.endswith(".bzl")

def _data(path, name):
    if name == "MODULE.bazel" or name.endswith((".BUILD", ".BUILD.bazel")):
        return True
    if name == "lang.json":
        return path.count("/") == 1
    if name == "pins.json" or path in (".bazelrc", ".dx/.gitattributes", ".dx/bazelrc"):
        return True
    return path.startswith(".github/workflows/") and name.endswith((".yml", ".yaml"))

def consumer_fixture_paths(paths):
    """Returns the text files among the consumer fixture paths, grouped by language."""
    langs = {}
    for path in paths:
        if not path.endswith(".png"):
            langs.setdefault(path.partition("/")[0], []).append(path)
    return langs

def with_default_modules(lang, texts, template, version):
    """Returns the fixture texts of a language, with the default consumer.MODULE.bazel added when it has none."""
    path = lang + "/tests/consumer/consumer.MODULE.bazel"
    if path in texts:
        return texts
    return dict(texts, **{path: template.replace("{version}", version)})

def e2e_generated(path):
    """True when dx generate or Bazel writes the e2e path, so @dx_consumer_fixtures//:e2e.json leaves it out."""
    return path.rpartition("/")[2] in (".dx", "MODULE.bazel.lock", "biome.json", "ruff.toml") or path.endswith("/third_party/rules_dx")

def _without_e2e_generated(readdir):
    def filtered(path):
        return [entry for entry in readdir(path) if not e2e_generated(path + "/" + entry.name)]

    return filtered

def _entry(parent, entry):
    is_dir = entry.is_dir
    return struct(
        name = entry.basename,
        is_dir = is_dir,
        is_link = is_dir and str(entry.realpath) != parent + "/" + entry.basename,
    )

def _readdir(root, watch = "yes"):
    def readdir(path):
        directory = root.get_child(*path.split("/")) if path else root
        parent = str(directory.realpath)
        return [_entry(parent, entry) for entry in directory.readdir(watch = watch)]

    return readdir

def snapshot_paths(paths):
    """Returns the paths of the BUILD and .bzl files and of the other texts tests read, from the sorted root-relative file paths."""
    sources = []
    files = []
    for path in paths:
        name = path.rpartition("/")[2]
        if _starlark(name):
            sources.append(path)
        elif _data(path, name):
            files.append(path)
    present = {path: True for path in paths}
    langs = [path.removesuffix("/lang.json") for path in files if path.count("/") == 1 and path.endswith("/lang.json")]
    files.extend([lang + "/README.md" for lang in langs if lang + "/README.md" in present])
    return struct(sources = sources, files = sorted(files))

def build_file_labels(paths):
    """Returns the label of the BUILD file of every package among the root-relative file paths."""
    names = {}
    for path in sorted(paths):
        package, _, name = path.rpartition("/")
        if name in ("BUILD", "BUILD.bazel"):
            names[package] = name
    return ["//{}:{}".format(package, name) for package, name in names.items()]

def link_files(rctx, links):
    """Links each path of links to its target, and watches all targets in one call when Bazel copies them instead of one restart per file."""
    for index, (link, target) in enumerate(links.items()):
        rctx.symlink(target, link)
        if index == 0 and rctx.path(link).realpath != target.realpath:
            rctx.watch(*links.values())

def _test_tags_sources_impl(rctx):
    """Symlinks the BUILD, .bzl and config files that tests read under snap/, declares the snapshot rule over them and lists the BUILD files in packages.bzl."""
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    ignored = ignored_patterns(rctx.read(root.get_child("REPO.bazel"), watch = "yes"))
    made = dx_ignored(rctx.read(root.get_child(".gitignore"), watch = "yes"))
    paths = [path for path in walk(ignored, _readdir(root)).files if path not in made]
    snapshot = snapshot_paths(paths)
    link_files(rctx, {
        "snap/" + path + SNAP_SUFFIX: root.get_child(*path.split("/"))
        for path in snapshot.sources + snapshot.files
    })
    rctx.file("packages.bzl", "BUILD_FILES = {}\n".format(json.encode_indent(build_file_labels(paths))))
    rctx.file("BUILD.bazel", """load("@rules_dx//tools/ci:test_tags_sources.bzl", "test_tags_sources")

test_tags_sources(
    name = "snapshot",
    files = %s,
    paths = %s,
    sources = %s,
    visibility = ["//visibility:public"],
)
""" % (
        json.encode_indent(["snap/" + path + SNAP_SUFFIX for path in snapshot.files]),
        json.encode_indent(paths),
        json.encode_indent(["snap/" + path + SNAP_SUFFIX for path in snapshot.sources]),
    ))
    return rctx.repo_metadata(reproducible = False)

test_tags_sources = repository_rule(
    implementation = _test_tags_sources_impl,
    doc = "Links the BUILD, .bzl and config files of the root module that tests read.",
)

def _consumer_fixtures_impl(rctx):
    """Writes <lang>.json with the texts under <lang>/tests/consumer, consumer.json with all of them, and e2e.json with the e2e workspace."""
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    readdir = _readdir(root, "no")
    roots = []
    for entry in _readdir(root)(""):
        if skipped(entry.name, entry, []) or not entry.is_dir:
            continue
        lang_json = root.get_child(entry.name, "lang.json")
        consumer = root.get_child(entry.name, "tests", "consumer")
        rctx.watch(lang_json)
        rctx.watch(consumer)
        if lang_json.exists and consumer.is_dir:
            rctx.watch_tree(consumer)
            roots.append(entry.name + "/tests/consumer")
    template = rctx.read(Label("//tools/testing/consumer:consumer_module.tmpl"), watch = "yes")

    version = rctx.read(root.get_child("MODULE.bazel"), watch = "yes").split(" version = \"", 1)[1].split("\"")[0]
    everything = {}
    exported = ["consumer.json"]
    fixtures = consumer_fixture_paths(walk([], readdir, roots).files)
    rctx.file("langs.bzl", """\"\"\"The languages with a consumer fixture.\"\"\"

CONSUMER_LANGS = %s
""" % json.encode_indent(sorted(fixtures)))
    for lang, paths in fixtures.items():
        texts = {path: rctx.read(root.get_child(*path.split("/")), watch = "no") for path in paths}
        texts = with_default_modules(lang, texts, template, version)
        rctx.file(lang + ".json", json.encode(texts))
        everything.update(texts)
        exported.append(lang + ".json")
    rctx.file("consumer.json", json.encode(everything))
    rctx.watch_tree(root.get_child("e2e"))
    e2e = walk([], _without_e2e_generated(readdir), ["e2e"]).files
    rctx.file("e2e.json", json.encode({path.removeprefix("e2e/"): rctx.read(root.get_child(*path.split("/")), watch = "no") for path in e2e}))
    exported.append("e2e.json")
    rctx.file("BUILD.bazel", "exports_files(%r)\n" % sorted(exported))
    return rctx.repo_metadata(reproducible = True)

consumer_fixtures = repository_rule(
    implementation = _consumer_fixtures_impl,
    doc = "Snapshots the text files under the tests/consumer directory of each language and under e2e.",
)

def api_skipped(name):
    """Whether api_fixtures leaves the consumer fixture file name out of @dx_api_fixtures."""
    return name == "consumer.MODULE.bazel"

def rebased_labels(text, package):
    """Returns the BUILD file text with its root-relative labels moved below the package."""
    first, rest = text.split("\"//", 1)[0], text.split("\"//")[1:]
    moved = [
        label if label.startswith(("conditions:", "visibility:")) else package + ("" if label.startswith(":") else "/") + label
        for label in rest
    ]
    return "\"//".join([first] + moved)

def _api_fixtures_impl(rctx):
    root = rctx.path(Label("//:MODULE.bazel")).dirname
    pending = []
    for lang in root.readdir(watch = "yes"):
        if not lang.is_dir or lang.basename.startswith((".", "bazel-")):
            continue
        consumer = lang.get_child("tests", "consumer")
        rctx.watch(consumer)
        if consumer.is_dir:
            pending.append((lang.basename + "/tests/consumer", consumer))
    for _ in range(_MAX_DIRS):
        if not pending:
            break
        path, directory = pending.pop()
        for entry in directory.readdir(watch = "yes"):
            child = path + "/" + entry.basename
            if entry.is_dir:
                pending.append((child, entry))
            elif not api_skipped(entry.basename):
                text = rctx.read(entry, watch = "yes")
                rctx.file(child, rebased_labels(text, "/".join(path.split("/")[:3])) if entry.basename == "BUILD.bazel" else text)
    if pending:
        fail("the consumer fixtures hold more than %d directories" % _MAX_DIRS)
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

api_fixtures = repository_rule(
    implementation = _api_fixtures_impl,
    doc = "Copies each <lang>/tests/consumer directory.",
)
