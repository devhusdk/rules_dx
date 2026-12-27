"""The checks on the one rule for module extension tags."""

load("//core:module_tags.bzl", "hub_annotations", "merged_list", "only_tag", "owner_tags", "repeated_tags", "root_tags", "unique_tags", "unlocked_annotation")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

def _modules(root = [], dependency = [], owner = []):
    return [
        struct(name = "app", is_root = True, tags = struct(pick = root)),
        struct(name = "dep", is_root = False, tags = struct(pick = dependency)),
        struct(name = "owner", is_root = False, tags = struct(pick = owner)),
    ]

def _tag(name, *values):
    return struct(name = name, values = list(values))

def _repeated_tag_impl(_ctx):
    only_tag(_modules(root = [_tag("first"), _tag("second")]), "fixture", "pick")

repeated_tag = rule(
    doc = "Reads the one tag of a root module that has two, which must fail.",
    implementation = _repeated_tag_impl,
)

def _repeated_name_impl(_ctx):
    unique_tags(_modules(root = [_tag("same", "x"), _tag("other"), _tag("same", "y")]), "fixture", "pick", lambda tag: tag.name)

repeated_name = rule(
    doc = "Reads the tags of a root module that names one thing twice, which must fail.",
    implementation = _repeated_name_impl,
)

def _foreign_tag_impl(_ctx):
    owner_tags(_modules(root = [_tag("mine")], owner = [_tag("theirs")]), "fixture", "pick", "owner", lambda tag: tag.name)

foreign_tag = rule(
    doc = "Reads the tags of an owner while the root module has one too, which must fail.",
    implementation = _foreign_tag_impl,
)

_A = _tag("a", "x", "bad")
_B = _tag("b", "y", "x", "bad")
_C = _tag("c", "z")

def _annotation(package, build_file):
    return struct(build_file = build_file, package = package)

def _hub_module(name, hubs, annotations, is_root = False):
    return struct(name = name, is_root = is_root, tags = struct(annotation = annotations, lock = [struct(name = hub) for hub in hubs]))

_ROOT_JASON = _annotation("jason", "root")
_DEP_PLUG = _annotation("plug", "dep")
_HUB_MODULES = [
    _hub_module("app", ["app_hub"], [_ROOT_JASON], is_root = True),
    _hub_module("dep", ["dep_hub"], [_annotation("jason", "dep"), _DEP_PLUG]),
]

_CASES = {
    "a dependency's tag is ignored": (_modules(dependency = [_A]), [], None, None, ["x"]),
    "a dependency's tags do not hide the owner's": (_modules(dependency = [_A, _B], owner = [_C]), [], None, _C, ["x", "y", "z"]),
    "no tag": (_modules(), [], None, None, []),
    "the root's tag replaces the owner's": (_modules(root = [_A], owner = [_C]), [_A], _A, _A, ["x", "bad", "z"]),
    "two tags of a dependency do not fail the root's": (_modules(root = [_A], dependency = [_B, _C]), [_A], _A, _A, ["x", "bad", "y", "z"]),
}

def _checks():
    checks = [
        expect_equal(
            case,
            (root_tags(modules, "pick"), only_tag(modules, "fixture", "pick"), only_tag(modules, "fixture", "pick", owner = "owner"), merged_list(modules, "pick", "values", ["x", "y", "z"])),
            (root, only, owned, merged),
        )
        for case, (modules, root, only, owned, merged) in _CASES.items()
    ]
    return checks + [
        expect_equal("tags of different names are all read", unique_tags(_modules(root = [_A, _B], dependency = [_A, _A]), "fixture", "pick", lambda tag: tag.name), [_A, _B]),
        expect_equal("only the owner's tags are read", owner_tags(_modules(dependency = [_A, _A], owner = [_B, _C]), "fixture", "pick", "owner", lambda tag: tag.name), [_B, _C]),
        expect_equal("the owner may be the root", owner_tags([struct(name = "owner", is_root = True, tags = struct(pick = [_A, _B]))], "fixture", "pick", "owner", lambda tag: tag.name), [_A, _B]),
        expect_equal("a second tag names both", repeated_tags("fixture", "pick", [_A, _B, _C]), ["fixture.pick may appear only once; found", _A, "and", _B]),
        expect_equal("a second tag of one name names both", repeated_tags("fixture", "pick", [_A, _B, _A], lambda tag: tag.name), ["fixture.pick may appear only once for a; found", _A, "and", _A]),
        expect_equal("a dependency annotates only its own hubs and the root replaces it there", hub_annotations(_HUB_MODULES, "fixture"), {"app_hub": {"jason": _ROOT_JASON}, "dep_hub": {"jason": _ROOT_JASON, "plug": _DEP_PLUG}}),
        expect_equal("an annotation of the root needs a locked package", unlocked_annotation(_HUB_MODULES, "fixture", ["plug"]), ["fixture.annotation names jason, which no fixture lock holds; found", _ROOT_JASON]),
        expect_equal("an annotation of a dependency needs none", unlocked_annotation(_HUB_MODULES, "fixture", ["jason"]), []),
    ]

module_tags_tests = load_tests(_checks)
