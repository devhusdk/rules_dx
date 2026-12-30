"""Builds each prebuilt tool's shipped bytes in one fixed configuration, beside its source bundle, licence texts and SOURCE manifest."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@dart_analyzer_source_files_upstream//:source_packages.bzl", DART_ANALYZER_KEY = "SOURCE_KEY")
load("@dx_prebuilt//:prebuilt.bzl", "PREBUILT", "UNPUBLISHED")
load("@llvm_prebuilt_runtimes//:index.bzl", "PREBUILT_RUNTIMES_KEY")
load("@package_metadata//providers:package_metadata_info.bzl", "PackageMetadataInfo")
load("//cli/prebuilt:tools.bzl", "ANY_HOST", "ARCHIVES", "JAR_TOOLS", "PREBUILT_TOOLS", "TOOLS", "archive_host", "asset_name", "deploy_jar", "released", "tool_host")
load("//config:runtime_reset.bzl", "transition_settings")
load("//core:package_metadata.bzl", "license_text_name")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "MIN_OS_FLOOR", "PLATFORMS")
load("//d/private/toolchain:pins.bzl", "LDC_RUNTIME_KEY")
load("//deploy/private/release:inventory.bzl", "crate_name_tag")
load("//fortran/private/toolchain:pins.bzl", "FLANG_RT")
load("//ruby/private:portable.bzl", "STRIPPED_KEY")
load(":fingerprint.bzl", "fingerprint")
load(":pin.bzl", "pinned_file", "prebuilt_bytes_test", "prebuilt_pin_test")

visibility("private")

FIXED_SETTINGS = {
    "host_compilation_mode": "opt",
    "host_conlyopt": [],
    "host_copt": [],
    "host_cxxopt": [],
    "host_macos_minimum_os": MIN_OS_FLOOR["macos"],
    Label("//cc/private/toolchain:macos_llvm"): True,
    Label("//config:prebuilt"): False,
}

FAMILIES = {
    "deadnix": "static",
    "gopackagesdriver": "go",
    "hlint": "haskell",
    "kcov": "static",
    "nixfmt": "haskell",
    "oapi_codegen": "go",
    "ormolu": "haskell",
    "progenitor": "static",
    "selene": "static",
    "taplo": "static",
    "topiary": "static",
    "weeder": "haskell",
}

ARCHIVE_BUILDS = {
    "dart_analyzer": struct(
        key = DART_ANALYZER_KEY,
        src = ":dart_analyzer",
    ),
    "flang_rt": struct(
        key = FLANG_RT["sha256"],
        src = ":flang_rt",
    ),
    "ldc_runtime": struct(
        key = LDC_RUNTIME_KEY,
        src = ":ldc_runtime_files_{platform}",
    ),
    "llvm_runtimes": struct(
        key = PREBUILT_RUNTIMES_KEY,
        src = "@llvm//prebuilt/runtimes:{platform}",
    ),
    "portable_ruby": struct(
        key = STRIPPED_KEY,
        src = ":stripped_ruby_{platform}",
    ),
    "source_files": struct(
        key = "",
        src = ":source_files",
    ),
}

_TOOLS_FLAG = str(Label(":tools"))

_EXTRA_EXECUTION_PLATFORMS = "//command_line_option:extra_execution_platforms"

_FEATURES = "//command_line_option:features"

_HOST_PLATFORM = "//command_line_option:host_platform"

def _recipe_transition_impl(settings, attr):
    return transition_settings(FIXED_SETTINGS) | {
        _TOOLS_FLAG: [],
        _EXTRA_EXECUTION_PLATFORMS: ([str(settings[_HOST_PLATFORM])] + attr.exec_platforms if attr.exec_platforms else []) + settings[_EXTRA_EXECUTION_PLATFORMS],
    }

_recipe_transition = transition(
    implementation = _recipe_transition_impl,
    inputs = [_EXTRA_EXECUTION_PLATFORMS, _HOST_PLATFORM],
    outputs = transition_settings(FIXED_SETTINGS).keys() + [_EXTRA_EXECUTION_PLATFORMS, _TOOLS_FLAG],
)

_GHC_MINGW = str(Label("//haskell/private/toolchain:ghc_mingw"))

_build_transition = transition(
    implementation = lambda settings, attr: {_FEATURES: settings[_FEATURES] + attr.build_features, _GHC_MINGW: attr.ghc_mingw},
    inputs = [_FEATURES],
    outputs = [_FEATURES, _GHC_MINGW],
)

RecipeSourcesInfo = provider(
    doc = "Source files a target's build reads, through every attribute but the private ones and toolchains.",
    fields = {
        "files": "Depset of source files.",
        "packages": "Depset of \"<repo>\\t<lock set>\\t<name>\\t<version>\" lines, one per crate or Cabal package target of an external repo, which license.toml [[inventory]] texts can license.",
        "texts": "Depset of licence texts: the licence-named source files, and the source files of the targets' package metadata.",
    },
)

_PREBUILT_KINDS = ["cc_import", "haskell_import", "prebuilt_archive_import"]

_TOOLCHAIN_ATTRS = ["macos_sdkroot", "toolchains"]

_PROGRAM_ATTRS = {"_run_binary": "tool"}

def _is_toolchain(kind):
    return kind.endswith("toolchain") or kind.endswith("_tools")

def _package(target, ctx):
    """Returns the lock set, name and version of a third-party crate or Cabal package target, or None."""
    version = getattr(ctx.rule.attr, "version", "")
    if not target.label.workspace_name or not version:
        return None
    crate = crate_name_tag(getattr(ctx.rule.attr, "tags", []))
    if crate:
        return ["cargo", crate, version]
    if ctx.rule.kind == "haskell_cabal_library":
        return ["cabal", ctx.rule.attr.package_name, version]
    return None

def _sources_aspect_impl(target, ctx):
    """Returns the sources, packages and texts of the target and its deps.

    A rule dep brings its own RecipeSourcesInfo, which leaves out prebuilt imports; only files and output files
    count as the target's own. Toolchains come in through private attributes, toolchains, and the macOS SDK a Rust
    rule links against through macos_sdkroot. A ready-made program a rule runs, such as the llvm-ar of a
    toolchain, is a tool and no source; a program the build compiles brings its own sources. Aspects do not propagate along package_metadata, so its texts come from
    PackageMetadataInfo: its source files are the texts of the package's licenses, the rest is generated JSON.
    """
    if ctx.rule.kind in _PREBUILT_KINDS or _is_toolchain(ctx.rule.kind):
        return [RecipeSourcesInfo(files = depset(), packages = depset(), texts = depset())]
    direct = []
    transitive = []
    transitive_packages = []
    transitive_texts = []
    for name in dir(ctx.rule.attr):
        if name.startswith("_") or name in _TOOLCHAIN_ATTRS:
            continue
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else value.keys() if type(value) == "dict" else [value]:
            if type(dep) != "Target":
                continue
            if RecipeSourcesInfo not in dep and _PROGRAM_ATTRS.get(ctx.rule.kind) == name:
                continue

            if RecipeSourcesInfo in dep:
                transitive.append(dep[RecipeSourcesInfo].files)
                transitive_packages.append(dep[RecipeSourcesInfo].packages)
                transitive_texts.append(dep[RecipeSourcesInfo].texts)
            elif DefaultInfo in dep:
                direct.append(dep[DefaultInfo].files)
    own = [f for f in depset(transitive = direct).to_list() if f.is_source]
    texts = [f for f in own if license_text_name(f.basename)]

    for metadata in getattr(ctx.rule.attr, "package_metadata", []):
        if PackageMetadataInfo in metadata:
            texts.extend([f for f in metadata[PackageMetadataInfo].files.to_list() if f.is_source])
    package = _package(target, ctx)
    return [RecipeSourcesInfo(
        files = depset(own, transitive = transitive),
        packages = depset(["\t".join([target.label.workspace_name] + package)] if package else [], transitive = transitive_packages),
        texts = depset(texts, transitive = transitive_texts),
    )]

sources_aspect = aspect(
    implementation = _sources_aspect_impl,
    doc = "Collects the source files and licence texts of a build, leaving out prebuilt imports and toolchains, which ship as binaries upstream.",
    attr_aspects = ["*"],
)

def _repo(f):
    return f.owner.workspace_name or "rules_dx"

def _member(f):
    path = f.short_path
    if path.startswith("../"):
        path = path.split("/", 2)[2]
    return _repo(f) + "/" + path

def _shipped(target):
    executable = target[DefaultInfo].files_to_run.executable
    if executable:
        return executable
    files = target[DefaultInfo].files.to_list()
    if len(files) != 1:
        fail("{} must build one file to ship, not {}".format(target.label, [f.short_path for f in files]))
    return files[0]

def _build_impl(ctx):
    asset = ctx.attr.asset
    binary = ctx.actions.declare_file(asset)
    ctx.actions.symlink(output = binary, target_file = _shipped(ctx.attr.src))
    closure = ctx.attr.closure[RecipeSourcesInfo]
    sources = closure.files.to_list()
    texts = closure.texts.to_list() + ([ctx.file._license] if any([not f.owner.workspace_name for f in sources]) else [])
    repos = sorted({_repo(f): None for f in sources}.keys())
    licensed = {_repo(f): None for f in texts}
    unlicensed = [repo for repo in repos if repo not in licensed]
    head = ctx.actions.declare_file(asset + ".SOURCE.head")
    ctx.actions.write(head, "".join(
        ["recipe {}\n".format(ctx.attr.recipe)] +
        (["key {}\n".format(ctx.attr.key)] if ctx.attr.key else []) +
        ["setting {}={}\n".format(setting, value) for setting, value in sorted(ctx.attr.settings.items())] +
        ["repo {}\n".format(repo) for repo in repos],
    ))
    manifest = ctx.actions.declare_file(asset + ".SOURCE")
    bundle = ctx.actions.declare_file(asset + ".source.tar.gz")
    licenses = ctx.actions.declare_file(asset + ".licenses.tar.gz")
    plan = ctx.actions.declare_file(asset + ".bundle")
    ctx.actions.write(plan, "".join(
        ["sources\t{}-source\t{}\n".format(asset, bundle.path), "licenses\t{}-licenses\t{}\n".format(asset, licenses.path)] +
        ["manifest\t{}\t{}\t{}\n".format(manifest.basename, head.path, manifest.path)] +
        ["source\t{}\t{}\n".format(_member(f), f.path) for f in sources] +
        ["text\t{}\t{}\n".format(_member(f), f.path) for f in texts] +
        ["unlicensed\t{}\n".format(repo) for repo in unlicensed] +
        ["package\t{}\n".format(line) for line in closure.packages.to_list() if line.split("\t")[0] in unlicensed] +
        ["policy\t{}\n".format(ctx.file._policy.path)] +
        ["fetched\t{}\n".format(f.path) for f in ctx.files._inventory_texts],
    ))
    ctx.actions.run(
        executable = ctx.executable._bundle,
        arguments = [plan.path],
        inputs = depset([plan, head, ctx.file._policy] + texts + ctx.files._inventory_texts, transitive = [closure.files]),
        outputs = [bundle, licenses, manifest],
        mnemonic = "PrebuiltBundle",
        progress_message = "Bundling the sources and licence texts of %{label}",
    )
    return [DefaultInfo(files = depset([binary, bundle, licenses, manifest]))]

_build = rule(
    implementation = _build_impl,
    doc = "Names a tool's shipped file after its asset and bundles the sources and licence texts its build reads.",
    cfg = _build_transition,
    attrs = {
        "asset": attr.string(mandatory = True, doc = "Release asset name of the shipped file."),
        "closure": attr.label(mandatory = True, aspects = [sources_aspect], doc = "Rule whose build closure the source bundle holds: src, or the rule src is an output of."),
        "build_features": attr.string_list(doc = "Features added for the build of src alone, not as host_features, which every exec tool of the build inherits, so fully_static_link would also reach tools that link against glibc."),
        "ghc_mingw": attr.bool(doc = "Resolve the bundled mingw C toolchain, as Haskell builds for Windows do."),
        "key": attr.string(doc = "Key of the inputs the consumer of an archive builds it from, recorded in the SOURCE manifest, so a consumer with other inputs builds from source."),
        "recipe": attr.string(mandatory = True, doc = "Label of the recipe, recorded in the SOURCE manifest."),
        "settings": attr.string_dict(doc = "Settings the recipe fixes, recorded in the SOURCE manifest."),
        "src": attr.label(mandatory = True, allow_files = True, doc = "Target that builds the shipped file."),
        "_bundle": attr.label(default = ":bundle", cfg = "exec", executable = True),
        "_inventory_texts": attr.label(default = "@dx_inventory_texts//:texts", allow_files = True),
        "_license": attr.label(default = "//:LICENSE", allow_single_file = True),
        "_policy": attr.label(default = "//:license.toml", allow_single_file = True),
    },
)

def _recipe_impl(ctx):
    return [ctx.attr.build[DefaultInfo]]

_recipe = rule(
    implementation = _recipe_impl,
    doc = "Builds build in the exec configuration of FIXED_SETTINGS, so the shipped bytes do not depend on the command line's target flags.",
    cfg = _recipe_transition,
    attrs = {
        "build": attr.label(mandatory = True, cfg = "exec", doc = "The _build target of the recipe."),
        "exec_platforms": attr.string_list(doc = "Execution platforms registered ahead of the others, after the host. Every Linux recipe names the same one, so the recipes share the tools they build."),
    },
)

def _src(tool, key):
    if tool in JAR_TOOLS:
        return deploy_jar(tool)
    if FAMILIES.get(tool) == "go":
        return "//go/private/tools/analysis/dx_go:{}_{}".format(tool, key)
    return TOOLS[tool].source

def recipe_keys(tool):
    """Returns the platform keys that name tool's recipes: its own, or ANY_HOST for a platform-independent tool."""
    return [ANY_HOST if key == "any" else key for key in TOOLS[tool].platforms]

def recipe_name(tool, key):
    """Returns the name of tool's recipe on the platform key."""
    return "{}_{}".format(tool, key)

def _exec_platforms(key):
    return [str(Label("//tools/platforms:{}_musl".format(key)))] if PLATFORMS[key]["os"] == "linux" else []

def _fingerprint(recipe, asset, target_compatible_with):
    fingerprint(
        name = recipe + "_fingerprint",
        asset = asset,
        tags = ["manual"],
        target = ":" + recipe,
        target_compatible_with = target_compatible_with,
    )

def _pin_tests(recipe, asset, pin_name, platform, target_compatible_with, key = ""):
    pin = pinned_file(PREBUILT, pin_name, platform)
    common = {
        "key": key,
        "pin_name": pin_name,
        "pinned_key": pin.key,
        "pinned_sha256": pin.sha256,
        "platform": platform,
        "recipe": ":" + recipe,
        "size": "small",
        "target_compatible_with": target_compatible_with,
        "unpublished_issue": UNPUBLISHED.get(pin_name, {}).get(platform, 0),
    }
    prebuilt_pin_test(
        name = recipe + "_pin_test",
        fingerprint = ":" + recipe + "_fingerprint",
        pinned_fingerprint = pin.fingerprint,
        **common,
    )
    prebuilt_bytes_test(
        name = recipe + "_bytes_test",
        asset = asset,
        tags = ["manual"],
        **common,
    )

def _recipe_set_impl(ctx):
    wanted = ctx.attr._tools[BuildSettingInfo].value
    unknown = [tool for tool in wanted if tool not in PREBUILT_TOOLS and tool not in ARCHIVES]
    if unknown:
        fail("{}: no recipe builds {}".format(_TOOLS_FLAG, ", ".join(unknown)))
    return [DefaultInfo(files = depset(transitive = [
        recipe[DefaultInfo].files
        for recipe, tool in ctx.attr.recipes.items()
        if not wanted or tool in wanted
    ]))]

_recipe_set = rule(
    implementation = _recipe_set_impl,
    doc = "The files of the recipes whose tool the tools flag names, or of every recipe when it names none.",
    attrs = {
        "recipes": attr.label_keyed_string_dict(doc = "Recipes and the tool or archive each one builds."),
        "_tools": attr.label(default = ":tools"),
    },
)

def _host_set(name, by_key, suffix):
    _recipe_set(
        name = name,
        recipes = select({
            ":" + key: {recipe + suffix: tool for recipe, tool in recipes.items()}
            for key, recipes in sorted(by_key.items())
        } | {"//conditions:default": {}}),
        tags = ["manual"],
    )

def prebuilt_recipes(name):
    """Declares one manual recipe per prebuilt tool or archive and platform it ships for, named <tool>_<key>, and name, the recipes of the host.

    Each recipe also gets <recipe>_fingerprint, listed for the host in <name>_fingerprints, and <recipe>_pin_test, a prebuilt_pin_test, which builds nothing of the recipe and fails when prebuilt.json does not pin its fingerprint, and the manual <recipe>_bytes_test, which builds it and compares the file. Both pass where prebuilt.json lists the file as unpublished. A platform without released prebuilts gets neither test. The manual suite <name>_bytes_tests runs every one of those.

    Args:
        name: Name of the target that holds the host's recipes.
    """
    by_key = {}
    for tool in PREBUILT_TOOLS:
        family = FAMILIES.get(tool, "")
        for platform, key in zip(TOOLS[tool].platforms, recipe_keys(tool)):
            host = tool_host(tool, platform)
            linux = PLATFORMS[host]["os"] == "linux"
            static = family in ["static", "haskell"] and linux
            build_features = ["fully_static_link"] if family == "haskell" and linux else []
            ghc_mingw = family == "haskell" and PLATFORMS[host]["os"] == "windows"
            recipe = recipe_name(tool, key)
            settings = {k: str(v) for k, v in transition_settings(FIXED_SETTINGS).items()}
            if static:
                settings["exec_platform"] = _exec_platforms(host)[0]
            if build_features:
                settings["features"] = "+" + ",".join(build_features)
            if ghc_mingw:
                settings[_GHC_MINGW] = "True"
            _build(
                name = recipe + "_build",
                asset = asset_name(tool, platform),
                build_features = build_features,
                closure = TOOLS[tool].source if tool in JAR_TOOLS else _src(tool, key),
                ghc_mingw = ghc_mingw,
                recipe = str(native.package_relative_label(recipe)),
                settings = settings,
                src = _src(tool, key),
                tags = ["manual"],
            )
            _recipe(
                name = recipe,
                build = ":" + recipe + "_build",
                exec_compatible_with = PLATFORMS[host]["libc"]["musl"]["constraints"] if static else [],
                exec_platforms = _exec_platforms(host),
                tags = ["manual"],
                # Why: a prebuilt is built only on the platform it is for.
                target_compatible_with = platform_constraints(host),
            )
            _fingerprint(recipe, asset_name(tool, platform), platform_constraints(host))
            if released(host):
                _pin_tests(
                    recipe = recipe,
                    asset = asset_name(tool, platform),
                    pin_name = tool,
                    platform = platform,
                    # Why: a prebuilt is built only on the platform it is for.
                    target_compatible_with = platform_constraints(host),
                )
            by_key.setdefault(host, {})[":" + recipe] = tool
    for archive, entry in ARCHIVES.items():
        for platform in entry.platforms:
            host = archive_host(platform)
            recipe = recipe_name(archive, platform.replace(".", "_"))
            src = ARCHIVE_BUILDS[archive].src.format(platform = platform)
            _build(
                name = recipe + "_build",
                asset = entry.asset.format(platform = platform),
                closure = src,
                key = ARCHIVE_BUILDS[archive].key,
                recipe = str(native.package_relative_label(recipe)),
                settings = {k: str(v) for k, v in transition_settings(FIXED_SETTINGS).items()},
                src = src,
                tags = ["manual"],
            )
            _recipe(
                name = recipe,
                build = ":" + recipe + "_build",
                exec_platforms = _exec_platforms(host),
                tags = ["manual"],
                # Why: a prebuilt is built only on the platform it is for.
                target_compatible_with = platform_constraints(host),
            )
            _fingerprint(recipe, entry.asset.format(platform = platform), platform_constraints(host))
            if released(host):
                _pin_tests(
                    recipe = recipe,
                    asset = entry.asset.format(platform = platform),
                    key = ARCHIVE_BUILDS[archive].key,
                    pin_name = archive,
                    platform = platform,
                    # Why: a prebuilt is built only on the platform it is for.
                    target_compatible_with = platform_constraints(host),
                )
            by_key.setdefault(host, {})[":" + recipe] = archive
    for key in by_key:
        native.config_setting(name = key, constraint_values = platform_constraints(key))
    _host_set(name, by_key, "")
    _host_set(name + "_fingerprints", by_key, "_fingerprint")
    native.test_suite(
        name = name + "_bytes_tests",
        tags = ["manual"],
        tests = sorted([recipe + "_bytes_test" for recipes in by_key.values() for recipe in recipes]),
    )
