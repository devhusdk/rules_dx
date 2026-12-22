"""The core module extensions: dx_pins, dx_licenses, dx_quality, dx_workspace, dx_prebuilt and dx_gazelle."""

load("//cli/prebuilt:extension.bzl", _dx_prebuilt = "dx_prebuilt")
load("//cli/prebuilt:gazelle.bzl", _dx_gazelle = "dx_gazelle")
load("//core:pins_data.bzl", "ARCHIVES", "DATA", "PINS", "QUALITY_NAMES", "TOOLCHAINS")
load("//core/modules:quality_members.bzl", "QUALITY_MEMBERS")
load("//core/quality:bundle_repo.bzl", _dx_quality_repo = "dx_quality_repo")
load("//core/quality:workspace_repo.bzl", "dx_workspace_repo")
load(":archive_starlark.bzl", "archive_starlark")
load(":cell_archive.bzl", "cell_archive_rule", "cell_repo")
load(":exec_alias_hub.bzl", "exec_alias_hub")
load(":fetch.bzl", "output_error")
load(":license.bzl", "LICENSE_IDS", "TERMS_LABEL", "accepted_terms", "terms_errors", "unknown_ids")
load(":pinned_archive.bzl", "ARCHIVE_TYPES", "pinned_archive")
load(":repo.bzl", "hub_repo")

_FILE_BUILD = """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "file",
    srcs = ["{path}"],
)
"""

_JAR_BUILD = """load("@rules_java//java:defs.bzl", "java_import")

package(default_visibility = ["//visibility:public"])

java_import(
    name = "jar",
    jars = ["downloaded.jar"],
)
"""

_REFRESH = "run `dx run //core/modules:update_pins_data` to regenerate core/pins_data.bzl"

def _check_name(names, tag, kind):
    if tag.name not in names:
        fail("dx_pins.{} {} is not in core/pins_data.bzl; {}".format(kind, tag.name, _REFRESH))

def _entry(table, tag, kind):
    _check_name(table, tag, kind)
    return table[tag.name]

def _dx_pins_impl(mctx):
    archives = []
    starlark = {}
    for mod in mctx.modules:
        for tag in mod.tags.data:
            _check_name(DATA.keys() + QUALITY_NAMES, tag, "data")
        for tag in mod.tags.pin:
            pins = _entry(PINS, tag, "pin")
            if tag.build == None:
                continue
            for cell, pin in pins["cells"].items():
                cell_archive_rule(name = cell_repo(tag.name, cell), build_file = tag.build, pin = json.encode(pin), tool = tag.name)
            if tag.toolchain_type != None:
                _entry(TOOLCHAINS, tag, "pin")
            if tag.exec_aliases:
                hub_repo(name = tag.name, files = {"BUILD.bazel": exec_alias_hub(tag.name, pins["cells"].keys(), tag.exec_aliases, tag.pins.package, served_by = tag.served_by)})
        for tag in mod.tags.archive:
            pin = _entry(ARCHIVES, tag, "archive")
            archives.append(tag.name)
            if tag.starlark:
                package, _, file = tag.starlark.rpartition("/")
                starlark["@{}//{}:{}".format(tag.name, package, file)] = tag.name
            kind = pin.get("type", "")
            error = output_error(tag.name, kind, pin.get("output", ""))
            if error:
                fail(error)
            files = {}
            download_as = ""
            archive_type = ""
            if kind == "file":
                download_as = "file/" + pin.get("path", "downloaded")
                files["file/BUILD.bazel"] = _FILE_BUILD.format(path = pin.get("path", "downloaded"))
            elif kind == "jar":
                download_as = "jar/downloaded.jar"
                files["jar/BUILD.bazel"] = _JAR_BUILD
            elif kind in ARCHIVE_TYPES:
                archive_type = kind
            elif kind:
                fail("{}: type '{}' is not file, jar or an archive type".format(tag.name, kind))
            pinned_archive(
                name = tag.name,
                build_file = tag.build,
                build_version = pin.get("version", ""),
                bzl_srcs = tag.bzl_srcs,
                download_as = download_as,
                dropped = tag.dropped,
                executable = pin.get("executable", False),
                extract_to = pin.get("output", ""),
                file_labels = {label: path for path, label in tag.files.items()},
                files = files,
                inner = tag.inner,
                license = tag.license,
                license_texts = tag.license_texts,
                patches = tag.patches,
                required = tag.required,
                sha256 = pin["sha256"],
                strip_prefix = pin.get("strip_prefix", ""),
                type = archive_type,
                urls = pin["urls"],
            )
    archive_starlark(name = "dx_archive_starlark", archives = sorted(archives), roots = starlark)
    return mctx.extension_metadata(reproducible = True)

dx_pins = module_extension(
    implementation = _dx_pins_impl,
    doc = "Creates the repositories of every pins.json: one per cell with an exec alias hub or toolchains, or one patched source archive.",
    tag_classes = {
        "archive": tag_class(
            doc = "One source archive from an archives entry of a pins.json, pruned and patched. The entry is exported as ARCHIVES[name] from //core:pins_data.bzl.",
            attrs = {
                "build": attr.label(allow_single_file = True, doc = "BUILD file written at the repository root; {version} is replaced by the entry's version."),
                "bzl_srcs": attr.bool(doc = "Adds @<name>//:dx_bzl_srcs, a public filegroup of every Starlark file, for starlark_doc_extract deps."),
                "dropped": attr.string_list(doc = "Paths deleted after extraction."),
                "files": attr.string_keyed_label_dict(allow_files = True, doc = "Repository path to a file written after pruning, before patching."),
                "inner": attr.string_list(doc = "Archives inside the downloaded one, such as data.tar.gz of a .deb, extracted into the repository and then deleted."),
                "key": attr.string(doc = "Entry under archives; defaults to name."),
                "license": attr.string(doc = "SPDX id of the archive's licence. Set, every target carries package metadata with license_texts as its texts, so a prebuilt built from it ships them."),
                "license_texts": attr.string_list(doc = "Repository paths of the licence texts; empty means the licence-named files at the archive root."),
                "name": attr.string(mandatory = True, doc = "Repository name."),
                "patches": attr.label_list(doc = "Patches applied in order with strip 1."),
                "pins": attr.label(mandatory = True, allow_single_file = True, doc = "JSON file with an archives object; an entry with type file or jar is downloaded without extraction, any other type names the archive format."),
                "required": attr.string_list(doc = "Paths the archive must ship."),
                "starlark": attr.string(doc = "The path of a file in a package of this archive, such as BUILD.bazel or cuda/BUILD.bazel, that locates it; its .bzl and .scl files are then copied into @dx_archive_starlark, whose cached repository rules //tools/testing:repo_rule_closure_test checks. Set it on every archive whose Starlark rules_dx loads."),
            },
        ),
        "data": tag_class(
            doc = "One pins.json read at load time only: no repository is made and the content is exported as DATA[name] from //core:pins_data.bzl, or as quality_data()[name] from quality_pins_data.bzl for dx_quality_* tags.",
            attrs = {
                "name": attr.string(mandatory = True, doc = "Key of the content in DATA."),
                "pins": attr.label(mandatory = True, allow_single_file = True, doc = "JSON file of version, cells and archives."),
            },
        ),
        "pin": tag_class(
            doc = "One pins.json: a repository per cell, whose toolchain() targets @dx_toolchains//<name> holds when toolchain_type is set.",
            attrs = {
                "build": attr.label(allow_single_file = True, doc = "BUILD file template; {binary} is replaced by the cell's binary path. Unset records the pins in pins_data.bzl only."),
                "compatible_with": attr.string(default = "exec", values = ["both", "exec", "target"], doc = "Which toolchain() constraint attributes the cell platform fills."),
                "exec_aliases": attr.string_list(doc = "Targets of each cell repository that the <name> repository exposes as aliases selecting the exec platform's cell; elsewhere they are incompatible for the reason in the lang.json next to pins."),
                "name": attr.string(mandatory = True, doc = "Repository name, or the prefix of the cell repositories."),
                "pins": attr.label(mandatory = True, allow_single_file = True, doc = "JSON file of version and cells."),
                "served_by": attr.string_dict(doc = "Platform key without a pin to the pinned cell whose repository the exec_aliases select there."),
                "toolchain_type": attr.label(doc = "Toolchain type of the cells' toolchain() targets; unset for a tool reached only through exec_aliases."),
            },
        ),
    },
)

def _dx_licenses_impl(mctx):
    ids = []
    tags = []
    for mod in mctx.modules:
        if not mod.is_root:
            continue
        for tag in mod.tags.accept:
            unknown = unknown_ids(tag.ids)
            if unknown:
                fail("dx_licenses: unknown license id " + ", ".join(unknown) + "; the ids are " + ", ".join(LICENSE_IDS))
            ids.extend([name for name in tag.ids if name not in ids])
            tags.append(tag)
    terms = json.decode(mctx.read(Label(TERMS_LABEL)))
    errors = terms_errors(terms, tags)
    if errors:
        fail("\n".join(errors))
    hub_repo(name = "dx_licenses", files = {"BUILD.bazel": "", "accepted.json": json.encode(accepted_terms(terms, ids))})
    return mctx.extension_metadata(reproducible = True)

dx_licenses = module_extension(
    implementation = _dx_licenses_impl,
    doc = "Accepts licenses for restricted downloads. Only root-module tags count.",
    tag_classes = {
        "accept": tag_class(
            doc = "Accepts the listed license ids.",
            attrs = {
                "ids": attr.string_list(mandatory = True, doc = "License ids: " + ", ".join(LICENSE_IDS) + "."),
                "terms_sha256": attr.string_dict(doc = "The terms hash each id was accepted at, as `dx init --accept-license` writes it. A hash that no longer matches the license's current terms fails with the tag to re-accept."),
            },
        ),
    },
)

def _dx_quality_impl(mctx):
    _dx_quality_repo(name = "dx_quality", members = json.encode(QUALITY_MEMBERS))
    return mctx.extension_metadata(reproducible = True)

dx_quality = module_extension(
    implementation = _dx_quality_impl,
    doc = "Creates @dx_quality, whose bundles.bzl is made lazily from --repo_env=DX_QUALITY_SET; load it only through //core/quality:bundles.bzl.",
)

def _dx_workspace_impl(mctx):
    dx_workspace_repo(name = "dx_workspace")
    return mctx.extension_metadata(reproducible = True)

dx_workspace = module_extension(
    implementation = _dx_workspace_impl,
    doc = "Creates @dx_workspace, the quality policy and root tool configs of the workspace being built; load it only through //config.",
)

dx_prebuilt = _dx_prebuilt

dx_gazelle = _dx_gazelle
