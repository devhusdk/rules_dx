"""The repository rule that downloads and unpacks the pinned Qt archives of one cell and Qt module."""

load("//core:cc_driver.bzl", "CL_PATH_MAP_FEATURE")
load("//core:fetch.bzl", "fetch_pinned")
load("//core:fetch_files.bzl", "fetch_files")
load("//core:seven_zip.bzl", "decode_seven_zip", "seven_zip_extract", "seven_zip_fetch", "seven_zip_host", "seven_zip_host_error", "seven_zip_reads_rpm")
load(":modules.bzl", "LAYOUTS", "MODULES")

visibility(["//qt/tests"])

VCRUNTIME_FILES = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll"]

SHARED_TARGETS = dict([(name, "qttools") for name in ["licenses", "runtime", "sbom"]] + [("needs", "qtbase")])

TOOLS = {
    "lrelease": struct(data = [], path = "bin/lrelease"),
    "moc": struct(data = [], path = "libexec/moc"),
    "qmlformat": struct(data = ["bin/qt.conf", ":plugins", ":qml_imports"], path = "bin/qmlformat"),
    "qmllint": struct(data = ["bin/qt.conf", ":plugins", ":qml_imports"], path = "bin/qmllint"),
    "qmltyperegistrar": struct(data = [], path = "libexec/qmltyperegistrar"),
    "rcc": struct(data = [], path = "libexec/rcc"),
    "uic": struct(data = [], path = "libexec/uic"),
}

_CELL_PREFIX = "dx_qt_"

_EXTRACT = "_extract"

_SEVEN_ZIP = "_dx_7zip"

_LINKS = ["-snld20"]

_KINDS = {
    "list": "a list",
    "object": "an object",
    "runtime": "an object or null",
    "string": "a string",
    "strings": "a list of strings",
    "table": "an object of string lists",
}

_SPEC_FIELDS = {"archives": "object", "directory": "string", "release": "string", "runtime": "runtime"}

_SPEC_OPTIONAL = {"needs": "object"}

_NEEDS_FIELDS = {"library": "table", "plugin": "table", "runtime_plugin": "table"}

_ARCHIVE_FIELDS = {"archive": "string", "sha256": "string"}

_RUNTIME_FIELDS = {"arch": "string", "font": "object", "license_texts": "object", "packages": "list", "release": "string"}

_RUNTIME_OPTIONAL = {"glibc": "string", "libstdcxx": "string"}

_FONT_FIELDS = {
    "file": "string",
    "fonts": "strings",
    "license": "string",
    "license_dir": "string",
    "name": "string",
    "repository": "string",
    "sha256": "string",
}

_PACKAGE_FIELDS = {
    "closure": "string",
    "file": "string",
    "libraries": "strings",
    "license": "string",
    "license_dir": "string",
    "license_from": "string",
    "name": "string",
    "repository": "string",
    "sha256": "string",
}

_PACKAGE_OPTIONAL = {"display_libraries": "strings"}

_TEXT_FIELDS = {"sha256": "string", "url": "string"}

_QML = [":qml", ":network", ":core"]

_CLOSURE_DEPS = [":closure", ":gui_closure"]

_MODULE_FILES = {"qtbase": "Core", "qtdeclarative": "Qml", "qttools": "Linguist"}

_MERGED = ["bin", "lib", "metatypes", "plugins", "qml"]

_LIBRARIES = {
    "core": struct(define = "QT_CORE_LIB", deps = [":closure"], headers = ["QtCore"], module = "qtbase", name = "Core"),
    "dbus": struct(define = "QT_DBUS_LIB", deps = [":core"], headers = ["QtDBus"], module = "qtbase", name = "DBus"),
    "gui": struct(define = "QT_GUI_LIB", deps = [":dbus", ":core", ":gui_closure"], headers = ["QtGui"], module = "qtbase", name = "Gui"),
    "network": struct(define = "QT_NETWORK_LIB", deps = [":core"], headers = ["QtNetwork"], module = "qtbase", name = "Network"),
    "opengl": struct(define = "QT_OPENGL_LIB", deps = [":gui", ":core"], headers = ["QtOpenGL"], module = "qtbase", name = "OpenGL"),
    "qml": struct(define = "QT_QML_LIB", deps = [":network", ":core"], headers = ["QtQml", "QtQmlIntegration"], module = "qtdeclarative", name = "Qml"),
    "qml_meta": struct(define = "QT_QMLMETA_LIB", deps = [":qml_models", ":qml_worker_script"] + _QML, headers = ["QtQmlMeta"], module = "qtdeclarative", name = "QmlMeta"),
    "qml_models": struct(define = "QT_QMLMODELS_LIB", deps = _QML, headers = ["QtQmlModels"], module = "qtdeclarative", name = "QmlModels"),
    "qml_worker_script": struct(define = "QT_QMLWORKERSCRIPT_LIB", deps = _QML, headers = ["QtQmlWorkerScript"], module = "qtdeclarative", name = "QmlWorkerScript"),
    "quick": struct(define = "QT_QUICK_LIB", deps = [":qml_meta", ":opengl", ":gui"] + _QML, headers = ["QtQuick"], module = "qtdeclarative", name = "Quick"),
    "quick_test_library": struct(define = "QT_QUICKTEST_LIB", deps = [":quick", ":test"], headers = ["QtQuickTest"], module = "qtdeclarative", name = "QuickTest"),
    "test": struct(define = "QT_TESTLIB_LIB", deps = [":core"], headers = ["QtTest"], module = "qtbase", name = "Test"),
    "widgets": struct(define = "QT_WIDGETS_LIB", deps = [":gui", ":core"], headers = ["QtWidgets"], module = "qtbase", name = "Widgets"),
}

_FONTS_CONF = """<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <dir prefix="relative">.</dir>
</fontconfig>
"""

def cell_repository_name(cell):
    """Returns the repository name prefix of one qualified cell."""
    return _CELL_PREFIX + cell

def target_module(target):
    """Returns the Qt module whose repository defines one hub target."""
    if target in SHARED_TARGETS:
        return SHARED_TARGETS[target]
    for module in sorted(MODULES.keys()):
        if target in MODULES[module].targets:
            return module
    return None

def hub_targets():
    """Returns every target name the hub repository exposes."""
    names = list(SHARED_TARGETS.keys())
    for module in MODULES.values():
        names.extend(module.targets)
    return sorted(names)

def is_base_module(module):
    """Returns whether module requires no other module, so its repository also carries the cell's shared archives and license texts."""
    return len(MODULES[module].requires) == 0

def archive_keys(entry):
    """Returns the archive keys a cell pins besides its Qt modules."""
    return ["icu"] if len(entry.layout.icu_libraries) > 0 else []

def _strings(value):
    return type(value) == "list" and all([type(item) == "string" for item in value])

def _kind_ok(value, kind):
    if kind == "strings":
        return _strings(value)
    if kind == "object":
        return type(value) == "dict"
    if kind == "table":
        return type(value) == "dict" and all([_strings(item) for item in value.values()])
    if kind == "runtime":
        return value == None or type(value) == "dict"
    return type(value) == kind

def _decode(where, value, required, optional, errors):
    if type(value) != "dict":
        errors.append(where + " is not an object")
        return None
    before = len(errors)
    fields = {}
    for key in sorted(value.keys()):
        kind = required.get(key, optional.get(key))
        if kind == None:
            errors.append(where + " has unknown key '" + key + "'")
        elif not _kind_ok(value[key], kind):
            errors.append(where + " '" + key + "' is not " + _KINDS[kind])
        else:
            fields[key] = value[key]
    for key in sorted(required.keys()):
        if key not in value:
            errors.append(where + " is missing '" + key + "'")
    return fields if len(errors) == before else None

def _runtime_from_json(where, value, errors):
    fields = _decode(where, value, _RUNTIME_FIELDS, _RUNTIME_OPTIONAL, errors)
    if fields == None:
        return None
    before = len(errors)
    font = _decode(where + ".font", fields["font"], _FONT_FIELDS, {}, errors)
    packages = []
    for index, package in enumerate(fields["packages"]):
        decoded = _decode(where + ".packages[" + str(index) + "]", package, _PACKAGE_FIELDS, _PACKAGE_OPTIONAL, errors)
        if decoded != None:
            packages.append(struct(**decoded))
    texts = {}
    for key in sorted(fields["license_texts"].keys()):
        text = _decode(where + ".license_texts." + key, fields["license_texts"][key], _TEXT_FIELDS, {}, errors)
        if text != None:
            texts[key] = struct(**text)
    if len(errors) > before:
        return None
    fields["font"] = struct(**font)
    fields["license_texts"] = texts
    fields["packages"] = packages
    return struct(**fields)

def cell_from_json(name, data, layout):
    """Returns one cell entry decoded from its JSON spec, and one error string per rejected field."""
    errors = []
    where = "cell '" + name + "' spec"
    spec = _decode(where, data, _SPEC_FIELDS, _SPEC_OPTIONAL, errors)
    if spec == None:
        return None, errors
    archives = {}
    for key in sorted(spec["archives"].keys()):
        archive = _decode(where + " archives." + key, spec["archives"][key], _ARCHIVE_FIELDS, {}, errors)
        if archive != None:
            archives[key] = struct(**archive)
    runtime = None
    if spec["runtime"] != None:
        runtime = _runtime_from_json(where + " runtime", spec["runtime"], errors)
    needs = None
    if "needs" in spec:
        decoded = _decode(where + " needs", spec["needs"], _NEEDS_FIELDS, {}, errors)
        if decoded != None:
            needs = struct(**decoded)
    if len(errors) > 0:
        return None, errors
    return struct(
        archives = archives,
        blocker = "",
        directory = spec["directory"],
        layout = layout,
        needs = needs,
        release = spec["release"],
        runtime = runtime,
    ), []

def url_for(entry, key, mirror):
    """Returns the download URL of one Qt archive of one cell entry."""
    return mirror + "/" + entry.directory + "/" + entry.archives[key].archive

def runtime_url_for(runtime, package, mirror):
    """Returns the download URL of one package of one runtime closure."""
    return mirror + "/" + runtime.release + "/" + package.repository + "/" + runtime.arch + "/os/Packages/" + package.file.replace("+", "%2B")

def canonical_id_for(url):
    """Returns the stable cache identity for one download URL."""
    return "dx-qt-archive:" + url

def closure_libraries(entry, closure):
    """Returns the sonames of one runtime closure a Qt library of one cell entry links against."""
    names = list(entry.layout.icu_libraries) if closure == "core" else []
    for package in entry.runtime.packages:
        if package.closure == closure:
            for library in package.libraries:
                names.append(library.split("/")[-1])
        if closure == "display":
            for library in getattr(package, "display_libraries", []):
                names.append(library.split("/")[-1])
    return sorted(names)

def _unsupported(name, reason):
    return [
        "qt_unsupported(",
        '    name = "%s",' % name,
        '    reason = "%s",' % reason,
        ")",
        "",
    ]

def _dep_label(dep, module, prefix):
    name = dep.removeprefix(":")
    owner = _LIBRARIES[name].module if name in _LIBRARIES else "qtbase"
    return dep if owner == module else "@%s_%s//:%s" % (prefix, owner, name)

def _library(name, spec, layout, closures, prefix):
    deps = [_dep_label(dep, spec.module, prefix) for dep in spec.deps if closures or dep not in _CLOSURE_DEPS]
    library = "lib/" + layout.library(spec.name)
    lines = []
    if layout.link == "import":
        lines.extend([
            "cc_import(",
            '    name = "%s_import",' % name,
            '    interface_library = "%s",' % library,
            '    shared_library = "%s",' % layout.shared(spec.name),
            ")",
            "",
        ])
        link = []
        deps = [":" + name + "_import"] + deps
    elif layout.link == "framework":
        link = [
            '    additional_linker_inputs = glob(["%s/**"]),' % library.rpartition("/")[0],
            '    linkopts = ["$(execpath %s)"],' % library,
        ]
    else:
        link = ['    srcs = ["%s"],' % library]
    if closures and spec.module != "qtbase":
        link = link + ['    data = [":runtime"],']
    return lines + [
        "cc_library(",
        '    name = "%s",' % name,
    ] + link + [
        "    hdrs = glob([%s])," % ", ".join(['"include/%s/**"' % headers for headers in spec.headers]),
        "    includes = [%s]," % ", ".join(['"include"'] + ['"include/%s"' % headers for headers in spec.headers]),
        '    defines = ["%s"],' % spec.define,
        '    features = ["external_include_paths"],',
        "    deps = [%s]," % ", ".join(['"%s"' % dep for dep in deps]),
        ")",
        "",
    ]

def _count_tests(name, library, private_headers, headers, version, deps):
    """Returns library plus an object that fails a program whose test run has no test function."""
    private = ", ".join(['"include/%s/%s%s"' % (header, version, inner) for header in headers for inner in ["", "/" + header]])
    return [
        "cc_library(",
        '    name = "%s",' % private_headers,
        "    includes = [%s]," % private,
        '    features = ["external_include_paths"],',
        "    deps = [%s]," % ", ".join(['"%s"' % dep for dep in [":" + library] + deps]),
        ")",
        "",
        "cc_library(",
        '    name = "%s_compile",' % name,
        '    srcs = ["%s"],' % Label("//qt/private:count_tests.cc"),
        '    features = ["external_include_paths", "%s"],' % CL_PATH_MAP_FEATURE,
        "    linkstatic = True,",
        '    visibility = ["//visibility:private"],',
        '    deps = [":%s"],' % private_headers,
        ")",
        "",
        "filegroup(",
        '    name = "%s_object",' % name,
        '    srcs = [":%s_compile"],' % name,
        '    output_group = "compilation_outputs",',
        '    visibility = ["//visibility:private"],',
        ")",
        "",
        "cc_library(",
        '    name = "%s",' % name,
        '    additional_linker_inputs = [":%s_object"],' % name,
        '    linkopts = ["$(execpath :%s_object)"],' % name,
        '    deps = [":%s"],' % library,
        ")",
        "",
    ]

def _tool(name, layout):
    tool = TOOLS[name]
    path = layout.tool(tool.path)
    library = ['    library = "lib/%s",' % layout.library("Core")] if layout.os == "linux" else []
    return [
        "qt_tool(",
        '    name = "%s",' % name,
        '    program = "%s",' % path,
    ] + library + [
        "    data = [%s]," % ", ".join(['"%s"' % label for label in tool.data] + ['":runtime"']),
        ")",
        "",
    ]

def _closure(entry, name, closure):
    lines = [
        "cc_library(",
        '    name = "%s",' % name,
        "    srcs = [",
    ]
    for library in closure_libraries(entry, closure):
        if not library.startswith("libstdc++"):
            lines.append('        "lib/%s",' % library)
    lines.extend([
        "    ],",
        '    data = [":runtime"],',
        '    linkopts = ["-Wl,--allow-shlib-undefined"],',
        '    visibility = ["//visibility:private"],',
        ")",
        "",
    ])
    return lines

def _filegroup(name, srcs):
    return [
        "filegroup(",
        '    name = "%s",' % name,
        "    srcs = %s," % srcs,
        ")",
        "",
    ]

def _needs(cell, needs):
    if needs == None:
        return _unsupported("needs", "cell '" + cell + "' spec carries no needs tables; qt_bundle cannot package it")
    return [
        "qt_needs(",
        '    name = "needs",',
        "    library = %r," % needs.library,
        "    plugin = %r," % needs.plugin,
        "    runtime_plugin = %r," % needs.runtime_plugin,
        ")",
        "",
    ]

def _merged(name, glob, labels):
    srcs = glob + "".join([' + ["%s"]' % label for label in labels])
    return _filegroup(name, srcs)

def cell_build(cell, entry, module, rules_cc, unsupported, needs, tool, repository = ""):
    """Returns the BUILD file of one Qt module repository of one acquired cell."""
    layout = entry.layout
    prefix = repository if repository != "" else cell_repository_name(cell)
    required = ["@%s_%s" % (prefix, name) for name in MODULES[module].requires]
    owned = [target for target in hub_targets() if target_module(target) == module]
    lines = [
        'load("%s", "cc_import", "cc_library")' % rules_cc,
        'load("%s", "qt_needs")' % needs,
        'load("%s", "qt_tool")' % tool,
        'load("%s", "qt_unsupported")' % unsupported,
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ]
    lines.extend(_filegroup("runtime", 'glob(["%s"])' % layout.runtime_glob))
    if len(required) == 0:
        lines.extend(_filegroup("licenses", 'glob(["licenses/**"])'))
        lines.extend(_filegroup("sbom", 'glob(["sbom/*.spdx.json"])'))
    else:
        lines.extend(_merged("licenses", 'glob(["licenses/**"], allow_empty = True)', [label + "//:licenses" for label in required]))
        lines.extend(_merged("sbom", 'glob(["sbom/*.spdx.json"])', [label + "//:sbom" for label in required]))
    if "needs" in owned:
        lines.extend(_needs(cell, entry.needs))
    if "fonts" in owned:
        if entry.runtime != None:
            lines.extend(_closure(entry, "closure", "core"))
            lines.extend(_closure(entry, "gui_closure", "gui"))
            lines.extend(_filegroup("fonts", "[%s]" % ", ".join(['"fonts/fonts.conf"'] + ['"fonts/%s"' % font.split("/")[-1] for font in entry.runtime.font.fonts])))
        elif layout.os == "windows":
            lines.extend(_filegroup("fonts", '["fonts/DejaVuSans.ttf"]'))
        else:
            lines.extend(_filegroup("fonts", "[]"))
    if "platforms" in owned:
        lines.extend(_filegroup("platforms", "[%s]" % ", ".join(['"plugins/platforms/%s"' % plugin for plugin in layout.platform_plugins])))
        for name in sorted(layout.display_plugins.keys()):
            lines.extend(_filegroup("display_" + name, "[%s]" % ", ".join(['"%s"' % plugin for plugin in layout.display_plugins[name]])))
        for name in sorted(layout.runtime_plugins.keys()):
            lines.extend(_filegroup("plugins_" + name, "[%s]" % ", ".join(['"%s"' % plugin for plugin in layout.runtime_plugins[name]])))
    for name in sorted(_LIBRARIES.keys()):
        if _LIBRARIES[name].module == module:
            lines.extend(_library(name, _LIBRARIES[name], layout, entry.runtime != None, prefix))
    if "count_tests" in owned:
        lines.extend(_count_tests("count_tests", "test", "test_private_headers", ["QtCore", "QtTest"], _release_version(entry), []))
    if "quick_test" in owned:
        lines.extend(_count_tests("quick_test", "quick_test_library", "quick_test_private_headers", ["QtQuickTest"], _release_version(entry), [_dep_label(":test_private_headers", module, prefix)]))
    if "metatypes" in owned:
        lines.extend(_filegroup("metatypes", 'glob(["metatypes/*.json"])'))
    if "qml_imports" in owned:
        lines.extend(_filegroup("qml_imports", 'glob(["qml/**"])'))
        lines.extend(_filegroup("qml_runtime", 'glob(["%s"])' % layout.runtime_glob if layout.os == "windows" else "[]"))
        lines.extend(_filegroup("qtqml_qmldir", '["qml/QtQml/qmldir"]'))
        lines.extend(_filegroup("plugins", 'glob(["%s"])' % layout.plugin_glob))
    for name in sorted(TOOLS.keys()):
        if name in owned:
            lines.extend(_tool(name, layout))
    defined = {}
    for line in lines:
        if line.startswith('    name = "'):
            defined[line.split('"')[1]] = True
    for name in owned:
        if name not in defined:
            lines.extend(_unsupported(name, "not available on the " + cell + " Qt cell"))
    return "\n".join(lines)

def stub_build(module, unsupported, reason):
    """Returns the BUILD file of one Qt module repository whose cell cannot be acquired on this host."""
    lines = [
        'load("%s", "qt_unsupported")' % unsupported,
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ]
    files = ["licenses", "runtime", "sbom"]
    for name in files:
        lines.extend(_filegroup(name, "[]"))
    for name in hub_targets():
        if target_module(name) == module and name not in files:
            lines.extend(_unsupported(name, reason))
    return "\n".join(lines)

def _move_real(ctx, source, destination):
    path = ctx.path(source)
    if not path.exists:
        fail("qt: '" + source + "' is missing from the pinned payload")
    if ctx.path(destination).exists:
        fail("qt: '" + destination + "' is provided twice")
    ctx.rename(path.realpath, destination)

def _file(url, sha256, path):
    return struct(canonical_id = canonical_id_for(url), path = path, sha256 = sha256, urls = [url])

def _rpm_root(package):
    return _EXTRACT + "/rpm/" + package.name

def _rpms(ctx, runtime):
    return [
        _file(runtime_url_for(runtime, package, ctx.attr.runtime_mirror), package.sha256, _rpm_root(package) + "/" + package.file)
        for package in runtime.packages + [runtime.font]
    ]

def _unpack_rpm(ctx, extractor, package):
    root = _rpm_root(package)
    seven_zip_extract(ctx, extractor, root + "/" + package.file, root)
    seven_zip_extract(ctx, extractor, root + "/" + package.file.removesuffix(".rpm") + ".cpio", root + "/root", _LINKS)
    return root + "/root"

def _place_runtime(ctx, extractor, runtime):
    roots = {}
    for package in runtime.packages:
        roots[package.name] = _unpack_rpm(ctx, extractor, package)
        for library in package.libraries + getattr(package, "display_libraries", []):
            _move_real(ctx, roots[package.name] + "/" + library, "lib/" + library.split("/")[-1])
    fonts = _unpack_rpm(ctx, extractor, runtime.font)
    for font in runtime.font.fonts:
        _move_real(ctx, fonts + "/" + font, "fonts/" + font.split("/")[-1])
    ctx.file("fonts/fonts.conf", _FONTS_CONF)
    ctx.rename(fonts + "/" + runtime.font.license_dir, "licenses/" + runtime.font.name)
    for package in runtime.packages:
        if package.license_from == package.name:
            ctx.rename(roots[package.name] + "/" + package.license_dir, "licenses/" + package.name)
    fetch_files(ctx, [
        _file(text.url, text.sha256, "licenses/" + key)
        for key, text in runtime.license_texts.items()
    ])
    for package in runtime.packages:
        if package.license_from != "" and package.license_from != package.name:
            for text in ctx.path("licenses/" + package.license_from).readdir():
                ctx.symlink(text, "licenses/" + package.name + "/" + text.basename)

def vcruntime_dlls(ctx, runtime):
    """Returns the VCRUNTIME_FILES in the MSVC repository whose BUILD.bazel file is runtime, and an error when it lacks one."""
    versions = runtime.same_package_label("versions.bzl")
    found = [line.partition(" = ")[2].strip("\"") for line in ctx.read(versions).splitlines() if line.startswith("VC_REDIST_VERSION = ")]
    if len(found) != 1:
        return [], "qt: " + str(versions) + " names " + str(len(found)) + " VC_REDIST_VERSION values, not one"
    arch = "arm64" if "arm64" in ctx.attr.cell else "x64"
    redist = ctx.path(runtime).dirname.get_child("sysroot/Contents/VC/Redist/MSVC/{}/{}".format(found[0], arch))
    dlls = {dll.basename.lower(): dll for directory in (redist.readdir() if redist.exists else []) for dll in directory.readdir()}
    missing = [name for name in VCRUNTIME_FILES if name not in dlls]
    if missing:
        return [], "qt: the " + ctx.attr.cell + " Qt cell ships the MSVC runtime, but " + str(redist) + " of the selected MSVC lacks " + ", ".join(missing)
    return [dlls[name] for name in VCRUNTIME_FILES], ""

def _place_vcruntime(ctx, runtime):
    """Copies the MSVC runtime DLLs from the repository whose BUILD.bazel file is runtime."""
    dlls, error = vcruntime_dlls(ctx, runtime)
    if error:
        fail(error)
    for dll in dlls:
        ctx.copy(dll, "bin/" + dll.basename)

def _normalize_frameworks(ctx):
    if not ctx.path("lib").exists:
        return
    for framework in ctx.path("lib").readdir():
        if not framework.basename.endswith(".framework"):
            continue
        name = framework.basename.removesuffix(".framework")
        ctx.delete("include/" + name)
        _move_real(ctx, "lib/" + framework.basename + "/Versions/A/Headers", "include/" + name)
        for link in ["Headers", "Resources", name, "Versions/Current"]:
            ctx.delete("lib/" + framework.basename + "/" + link)

def _drop_build_system_files(ctx):
    """Deletes the CMake, pkg-config, qmake and static archive files under lib that no rule reads."""
    if not ctx.path("lib").exists:
        return
    for entry in ctx.path("lib").readdir():
        name = entry.basename
        if name in ["cmake", "pkgconfig"] or name.startswith("objects-") or name.endswith((".a", ".la", ".prl")):
            ctx.delete(entry)

def _keep_sonames(ctx, version):
    """Keeps each Qt library under its soname only: a copy of a link holds the whole library and nothing loads the other names."""
    if not ctx.path("lib").exists:
        return
    for library in ctx.path("lib").readdir():
        if library.basename.endswith(".so." + version):
            link = "lib/" + library.basename.removesuffix("." + version)
            soname = link + "." + version.partition(".")[0]
            ctx.delete(link)
            ctx.delete(soname)
            ctx.rename(library, soname)

def _drop_other_sboms(ctx):
    """Deletes the SBOM formats beside the SPDX JSON files the sbom target serves."""
    for sbom in ctx.path("sbom").readdir():
        if not sbom.basename.endswith(".spdx.json"):
            ctx.delete(sbom)

def _drop_windows_unlinked(ctx):
    """Deletes each Windows debug build file beside its release twin and each static library under lib with no DLL in bin."""
    pending = [ctx.path(name) for name in _MERGED if ctx.path(name).exists]
    for _ in range(1000000):
        if len(pending) == 0:
            break
        entries = pending.pop().readdir()
        names = {entry.basename: True for entry in entries}
        for entry in entries:
            stem, dot, extension = entry.basename.rpartition(".")
            if entry.is_dir:
                pending.append(entry)
            elif dot and stem.endswith("d") and stem.removesuffix("d") + "." + extension in names:
                ctx.delete(entry)
    if len(pending) > 0:
        fail("qt: the extracted payload holds too many directories to scan")
    for entry in ctx.path("lib").readdir() if ctx.path("lib").exists else []:
        if entry.basename.endswith(".lib") and not ctx.path("bin/" + entry.basename.removesuffix(".lib") + ".dll").exists:
            ctx.delete(entry)

def _copy_required(ctx, root):
    """Copies in the entries of a required module repository that this one lacks."""
    pending = list(_MERGED)
    for _ in range(1000000):
        if len(pending) == 0:
            return
        relative = pending.pop()
        source = root.get_child(relative)
        if not source.exists:
            continue
        target = ctx.path(relative)
        if not target.exists:
            ctx.copy(source, relative, watch_src = "no")
        elif source.is_dir and target.is_dir:
            pending.extend([relative + "/" + child.basename for child in source.readdir()])
    fail("qt: '" + str(root) + "' holds too many entries to copy")

def _release_version(entry):
    """Returns the Qt version of one cell entry, which its release starts with."""
    return entry.release.partition("-")[0]

def _check_module(ctx, name, want):
    path = ctx.path("modules/" + name + ".json")
    if not path.exists:
        fail("qt: the pinned archives carry no modules/" + name + ".json")
    version = json.decode(ctx.read(path)).get("version", "")
    if version != want:
        fail("qt: modules/" + name + ".json is version '" + version + "', want " + want)

def _cell_entry(ctx):
    data = json.decode(ctx.attr.entry)
    entry, errors = cell_from_json(ctx.attr.cell, data["spec"], LAYOUTS[data["layout"]])
    if len(errors) > 0:
        fail("qt: " + "; ".join(errors))
    return entry

def _place_font(ctx):
    font = json.decode(ctx.attr.font)
    fetch_pinned(
        ctx,
        urls = font["url"],
        output = _EXTRACT + "/dejavu",
        sha256 = font["sha256"],
        canonical_id = canonical_id_for(font["url"]),
    )
    root = _EXTRACT + "/dejavu/dejavu-fonts-ttf-2.37"
    _move_real(ctx, root + "/ttf/DejaVuSans.ttf", "fonts/DejaVuSans.ttf")
    _move_real(ctx, root + "/LICENSE", "licenses/dejavu-sans-fonts/LICENSE")

def qt_cell(ctx):
    """Unpacks one Qt module of a cell and then merges in its required modules, so all modules unpack at the same time."""
    module = ctx.attr.module
    if module not in MODULES:
        fail("qt: module '" + module + "' is not one of " + ", ".join(sorted(MODULES.keys())))
    entry = _cell_entry(ctx)
    extractors = decode_seven_zip(ctx.attr.seven_zip)
    no_extractor = seven_zip_host_error(extractors, ctx.os.name, ctx.os.arch)
    if no_extractor:
        ctx.file("BUILD.bazel", stub_build(module, str(Label("//qt/private/toolchain:unsupported.bzl")), no_extractor))
        return ctx.repo_metadata(reproducible = True)
    if entry.runtime != None and not seven_zip_reads_rpm(seven_zip_host(ctx, extractors)):
        ctx.file("BUILD.bazel", stub_build(
            module,
            str(Label("//qt/private/toolchain:unsupported.bzl")),
            "the " + ctx.attr.cell + " Qt cell needs rpm runtime packages, which the pinned 7-Zip of this host cannot unpack",
        ))
        return ctx.repo_metadata(reproducible = True)
    base = is_base_module(module)
    layout = entry.layout
    version = _release_version(entry)
    extractor = seven_zip_fetch(ctx, extractors, _SEVEN_ZIP)
    archives = {
        key: _EXTRACT + "/" + entry.archives[key].archive
        for key in (archive_keys(entry) if base else []) + [module]
    }
    fetch_files(ctx, [
        _file(url_for(entry, key, ctx.attr.mirror), entry.archives[key].sha256, archive)
        for key, archive in archives.items()
    ] + (_rpms(ctx, entry.runtime) if base and entry.runtime != None else []))
    for key, archive in archives.items():
        kept = [layout.tool(path) if path.startswith("bin/") else path.format(version = version) for path in MODULES[key].files] if key in MODULES else []
        seven_zip_extract(ctx, extractor, archive, _EXTRACT + "/" + key if key == "icu" or len(kept) > 0 else ".", _LINKS)
        for path in kept:
            _move_real(ctx, _EXTRACT + "/" + key + "/" + path, path)
    if base:
        for library in layout.icu_libraries:
            _move_real(ctx, _EXTRACT + "/icu/" + library, "lib/" + library)
        texts = json.decode(ctx.attr.license_texts)
        fetch_files(ctx, [
            struct(canonical_id = text["canonical_id"], path = "licenses/" + key, sha256 = text["sha256"], urls = [text["url"]])
            for key, text in texts.items()
            if not key.startswith("icu/") or len(layout.icu_libraries) > 0
        ])
        if entry.runtime != None:
            _place_runtime(ctx, extractor, entry.runtime)
        if layout.os == "windows":
            if ctx.attr.msvc_runtime == None or ctx.attr.msvc_notice == None:
                fail("qt: the " + ctx.attr.cell + " Qt cell ships the MSVC runtime; declare it with qt.msvc_runtime(runtime = ..., notice = ...)")
            _place_font(ctx)
            _place_vcruntime(ctx, ctx.attr.msvc_runtime)
            ctx.file("licenses/msvc-redistributable/NOTICE.txt", ctx.read(ctx.attr.msvc_notice))
    if layout.link == "framework":
        _normalize_frameworks(ctx)
    _check_module(ctx, _MODULE_FILES[module], version)
    if not ctx.path("sbom/" + module + "-" + version + ".spdx.json").exists:
        fail("qt: the pinned archives carry no sbom/" + module + "-" + version + ".spdx.json")
    ctx.delete(_EXTRACT)
    _drop_build_system_files(ctx)
    _drop_other_sboms(ctx)
    if layout.os == "linux":
        _keep_sonames(ctx, version)
    if layout.os == "windows":
        _drop_windows_unlinked(ctx)
    if not base:
        ctx.file("bin/qt.conf", "[Paths]\nPrefix = ..\n")
    for label in ctx.attr.requires:
        _copy_required(ctx, ctx.path(label).dirname)
    ctx.file("BUILD.bazel", cell_build(
        ctx.attr.cell,
        entry,
        module,
        str(Label("@rules_cc//cc:defs.bzl")),
        str(Label("//qt/private/toolchain:unsupported.bzl")),
        str(Label("//qt/private/toolchain:needs.bzl")),
        str(Label("//qt/private/toolchain:tool.bzl")),
        ctx.attr.prefix,
    ))
    return ctx.repo_metadata(reproducible = True)

qt_cell_repo = repository_rule(
    implementation = qt_cell,
    attrs = {
        "cell": attr.string(
            doc = "Qt platform cell whose pinned archives are acquired.",
            mandatory = True,
        ),
        "entry": attr.string(
            doc = "JSON of the cell's spec and layout name.",
            mandatory = True,
        ),
        "font": attr.string(
            doc = "JSON with the url and sha256 of the fallback font the Windows base module ships.",
        ),
        "license_texts": attr.string(
            doc = "JSON of the license texts a base module ships, keyed by path under licenses/, each with url, sha256 and canonical_id.",
            default = "{}",
        ),
        "mirror": attr.string(
            doc = "Https address of the Qt online repository or a mirror of it.",
            mandatory = True,
        ),
        "module": attr.string(
            doc = "Qt module whose archive this repository extracts.",
            mandatory = True,
        ),
        "msvc_notice": attr.label(
            doc = "Notice text of the MSVC redistributable; Windows cells only.",
        ),
        "msvc_runtime": attr.label(
            doc = "BUILD.bazel file of the MSVC redistributable repository; Windows cells only.",
        ),
        "prefix": attr.string(
            doc = "Repository name prefix of the cell's module repositories.",
            mandatory = True,
        ),
        "requires": attr.label_list(
            doc = "BUILD.bazel files of the module repositories whose bin, lib, metatypes, plugins and qml entries are copied in.",
            default = [],
        ),
        "runtime_mirror": attr.string(
            doc = "Https address of the Qt runtime packages or a mirror of them.",
            mandatory = True,
        ),
        "seven_zip": attr.string(
            doc = "JSON of the pinned 7-Zip extractor of every host, from seven_zip_extractors.",
            mandatory = True,
        ),
    },
)
