"""Tests for the @dx_prebuilt plan, pins and hub BUILD text."""

load("//core:pins.bzl", "is_sha256")
load("//core/modules:versions.bzl", "ERROR_PRONE_JVM_FLAGS", "JVM_CHECK_HEAP_FLAGS")
load("//core/testing:build_text.bzl", "build_strings", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "load_tests")
load(":hub.bzl", "FROM_SOURCE", "GO_TOOLS", "PREBUILT_FLAG", "SOURCE_LABEL", "SOURCE_TOOLS", "alias_build", "consumer_build", "downloads_bzl", "dx_subcommand_build", "plan_assets", "plan_hub", "plan_jars", "plan_native_tools", "plan_python_tools", "plan_root", "python_tool_select", "read_prebuilt", "release_pins", "with_jars", "with_native_tools", "with_python_tools")
load(":launcher.bzl", "launcher_hub")
load(":pins.bzl", "DX_VERSION", "PINS", "SCHEMA", "URL_TEMPLATE")
load(":tools.bzl", "DEV_SOURCE_FALLBACK", "DX_ARGV0_TOOLS", "DX_SUBCOMMANDS", "JAR_TOOLS", "NATIVE_TOOLS", "PREBUILT_TOOLS", "PYTHON_BUNDLE_TOOLS", "RELEASE_HOSTS", "TOOLS", "asset_name", "deploy_jar", "registry_lines")

visibility("private")

_HASH = "0123456789abcdef" * 4

_PINNED = {"dx": {
    "linux_x86_64": _HASH,
    "windows_x86_64": _HASH,
}}

_ALL_PINNED = {"dx": {key: _HASH for key in TOOLS["dx"].platforms}}

def _override(url, os = "", cpu = ""):
    return struct(cpu = cpu, os = os, sha256 = _HASH, url = url)

def _mod(name, is_root, assets = []):
    return struct(name = name, is_root = is_root, tags = struct(asset = assets))

def _tag(sha256 = _HASH, name = "dx", os = "linux", cpu = "x86_64"):
    return struct(cpu = cpu, name = name, os = os, sha256 = sha256, url = "https://mirror/dx")

_NATIVE_BINARY_BZL = "@bazel_skylib//rules:native_binary.bzl"

def _actual(targets, name):
    """Returns the actual of alias name: its label, or the {condition: label} branches of its select."""
    actual = targets[name].kwargs["actual"]
    return actual.args[0] if type(actual) == "struct" else actual

def _prebuilt_mode(actual):
    """Returns the label an alias reaches with prebuilt tools on a platform that matches no setting: its default."""
    return actual["//conditions:default"] if type(actual) == "dict" else actual

def _aliases_reaching(targets, labels):
    """Returns the aliases whose prebuilt-mode branches reach any of labels."""
    reached = []
    for name, call in sorted(targets.items()):
        if call.kind != "alias":
            continue
        actual = _actual(targets, name)
        branches = [label for condition, label in actual.items() if condition != FROM_SOURCE] if type(actual) == "dict" else [actual]
        if [label for label in branches if label in labels]:
            reached.append(name)
    return reached

def _branches(branches, default):
    return dict(branches + [("//conditions:default", default)])

def _binary(targets, name):
    """Returns (src, out) of native_binary name, or the kind name has instead."""
    call = targets[name]
    return (call.kwargs["src"], call.kwargs["out"]) if call.kind == "native_binary" else call.kind

def _of_kind(targets, kind):
    return sorted([name for name, call in targets.items() if call.kind == kind])

def _declared(text, name):
    """Returns the kind of each call in text named name, so a repeated name shows up."""
    return [call.kind for call in parse_build(text).calls if call.kwargs.get("name") == name]

def _loads(text):
    return [call.args[0] for call in parse_build(text).calls if call.kind == "load"]

def _repo_labels(text, repo_prefix):
    return [label for label in build_strings(text) if label.startswith("@" + repo_prefix)]

def _checks():
    middle = plan_root([_mod("app", True), _mod("middle", False, assets = [_tag()])])
    badsha = plan_root([_mod("app", True, assets = [_tag("ABC")])])
    badname = plan_root([_mod("app", True, assets = [_tag(name = "dx-linux-x86_64")])])
    badcpu = plan_root([_mod("app", True, assets = [_tag(cpu = "arm64")])])
    twice = plan_root([_mod("app", True, assets = [_tag(), _tag()])])
    rooted = plan_root([_mod("rules_dx", True)])
    pinned_root = plan_root([_mod("app", True, assets = [_tag()]), _mod("rules_dx", False)])
    unpinned = plan_assets("dx", "1.2.3", {}, URL_TEMPLATE, {})
    pinned = plan_assets("dx", "1.2.3", _PINNED, URL_TEMPLATE, {})
    pinned_build = consumer_build(pinned)
    all_pinned_build = consumer_build(plan_assets("dx", "1.2.3", _ALL_PINNED, URL_TEMPLATE, {}))
    linux = [a for a in pinned if a.key == "linux_x86_64"][0]
    windows = [a for a in pinned if a.key == "windows_x86_64"][0]
    windows_arm = [a for a in pinned if a.key == "windows_aarch64"][0]
    mirrored = plan_assets("dx", "1.2.3", PINS, URL_TEMPLATE, {
        "linux_riscv64": _override("file:///dx", os = "linux", cpu = "riscv64"),
        "macos_aarch64": _override("https://mirror/dx", os = "macos", cpu = "aarch64"),
    })
    mirror = [a for a in mirrored if a.key == "macos_aarch64"][0]
    riscv = [a for a in mirrored if a.key == "linux_riscv64"][0]
    unpinned_build = consumer_build(unpinned)
    launchers = plan_native_tools("1.2.3", {"launcher": {"linux_x86_64": _HASH, "windows_x86_64": _HASH}}, URL_TEMPLATE, {})
    launcher_build = with_native_tools(unpinned_build, launchers, consumer = True)
    both_build = with_native_tools(pinned_build, launchers, consumer = True)
    launcher_root = plan_root([_mod("app", True, assets = [_tag(), _tag(name = "launcher")])], tools = ["dx"] + NATIVE_TOOLS)
    go_root = plan_root([_mod("app", True, assets = [_tag(name = "go")])], tools = ["dx", "go"])
    go_assets = plan_assets("go", "1.2.3", {}, URL_TEMPLATE, go_root.overrides["go"], exe = "dx-go", repo_prefix = "dx_go_prebuilt_")
    go_build = consumer_build(unpinned, go_assets)
    go_linux = [a for a in go_assets if a.key == "linux_x86_64"][0]
    go_all_pinned = plan_assets("go", "1.2.3", {"go": {key: _HASH for key in TOOLS["go"].platforms}}, URL_TEMPLATE, {}, exe = "dx-go", repo_prefix = "dx_go_prebuilt_")
    go_windows_arm = [a for a in go_all_pinned if a.key == "windows_aarch64"][0]
    source_jars = with_jars(alias_build(SOURCE_LABEL), plan_jars("1.2.3", {}, URL_TEMPLATE))
    pinned_jars = plan_jars("1.2.3", {"javac_check": {"any": _HASH}}, URL_TEMPLATE)
    pinned_jars_build = with_jars(pinned_build, pinned_jars)
    all_jars_build = with_jars(pinned_build, plan_jars("1.2.3", {t: {"any": _HASH} for t in JAR_TOOLS}, URL_TEMPLATE))
    javac = [j for j in pinned_jars if j.tool == "javac_check"][0]
    jar_root = plan_root([_mod("app", True, assets = [_tag(name = "javac_check", os = "any", cpu = "any")])], tools = ["dx"] + JAR_TOOLS)
    jar_linux = plan_root([_mod("app", True, assets = [_tag(name = "javac_check")])], tools = ["dx"] + JAR_TOOLS)
    dx_any = plan_root([_mod("app", True, assets = [_tag(os = "any", cpu = "any")])], tools = ["dx"] + JAR_TOOLS)
    overridden_javac = [j for j in plan_jars("1.2.3", {}, URL_TEMPLATE, jar_root.overrides) if j.tool == "javac_check"][0]
    source_native = with_native_tools(alias_build(SOURCE_LABEL), plan_native_tools("1.2.3", {}, URL_TEMPLATE, {}))
    native = plan_native_tools("1.2.3", {"topiary": {"linux_x86_64": _HASH, "windows_x86_64": _HASH}}, URL_TEMPLATE, {})
    native_build = with_native_tools(pinned_build, native)
    flatc_build = with_native_tools(pinned_build, plan_native_tools("1.2.3", {"flatc": {"linux_x86_64": _HASH, "windows_x86_64": _HASH}}, URL_TEMPLATE, {}))
    flatc_root = plan_root([_mod("app", True, assets = [_tag(name = "flatc")])], tools = ["dx", "go"] + NATIVE_TOOLS)
    release_tools = plan_native_tools("1.2.3", {"deadnix": {"windows_x86_64": _HASH}, "kcov": {"linux_arm64": _HASH, "linux_x86_64": _HASH}}, URL_TEMPLATE, {})
    release_tools_build = with_native_tools(alias_build(SOURCE_LABEL), release_tools)
    consumer_source = with_native_tools(alias_build(SOURCE_LABEL), plan_native_tools("1.2.3", {}, URL_TEMPLATE, {}), consumer = True)
    consumer_pinned = with_native_tools(pinned_build, release_tools, consumer = True)
    topiary_windows_arm = [a for a in native["topiary"] if a.key == "windows_aarch64"][0]
    source_haskell = with_native_tools(alias_build(SOURCE_LABEL), plan_native_tools("1.2.3", {}, URL_TEMPLATE, {}))
    weeder_pins = {"weeder": {"linux_arm64": _HASH, "windows_x86_64": _HASH}}
    pinned_haskell = plan_native_tools("1.2.3", weeder_pins, URL_TEMPLATE, {})
    pinned_haskell_build = with_native_tools(alias_build(SOURCE_LABEL), pinned_haskell)
    weeder_windows_arm = [a for a in pinned_haskell["weeder"] if a.key == "windows_aarch64"][0]
    runtime = plan_native_tools("1.2.3", {"runtime": {"linux_x86_64": _HASH, "windows_x86_64": _HASH}}, URL_TEMPLATE, {})
    runtime_build = with_native_tools(pinned_build, runtime, consumer = True)
    runtime_root = plan_root([_mod("app", True, assets = [_tag(name = "runtime")])], tools = ["dx", "go"] + NATIVE_TOOLS)
    tree_sitter = plan_native_tools("1.2.3", {"tree_sitter": {"windows_arm64": _HASH}}, URL_TEMPLATE, {})
    tree_sitter_build = with_native_tools(alias_build(SOURCE_LABEL), tree_sitter, consumer = True)
    tree_sitter_windows_arm = tree_sitter["tree_sitter"][0]
    tree_sitter_mac_build = with_native_tools(alias_build(SOURCE_LABEL), plan_native_tools("1.2.3", {"tree_sitter_dylib": {"macos_x86_64": _HASH}}, URL_TEMPLATE, {}), consumer = True)
    pcov = plan_native_tools("1.2.3", {"pcov": {"linux_x86_64": _HASH, "macos_arm64": _HASH}}, URL_TEMPLATE, {})
    pcov_build = with_native_tools(alias_build(SOURCE_LABEL), pcov, consumer = True)
    pcov_linux = [a for a in pcov["pcov"] if a.key == "linux_x86_64"][0]
    julia_internal = plan_native_tools("1.2.3", {"julia_internal": {"linux_x86_64": _HASH}}, URL_TEMPLATE, {})
    julia_internal_build = with_native_tools(alias_build(SOURCE_LABEL), julia_internal, consumer = True)
    tree_sitter_root = plan_root([_mod("app", True, assets = [_tag(name = "tree_sitter", os = "windows", cpu = "aarch64")])], tools = ["dx", "go"] + NATIVE_TOOLS)
    python_unpinned_build = with_python_tools(unpinned_build, plan_python_tools("1.2.3", {}, URL_TEMPLATE, {}))
    python_pins = {tool: {"linux_x86_64": _HASH, "windows_arm64": _HASH, "windows_x86_64": _HASH} for tool in PYTHON_BUNDLE_TOOLS}
    yamllint_only = with_python_tools(pinned_build, plan_python_tools("1.2.3", {"yamllint": {"linux_x86_64": _HASH}}, URL_TEMPLATE, {}))
    python_assets = plan_python_tools("1.2.3", python_pins, URL_TEMPLATE, {})
    python_build = with_python_tools(pinned_build, python_assets)
    all_pinned = plan_assets("dx", "1.2.3", _ALL_PINNED, URL_TEMPLATE, {})
    consumer_dx = dx_subcommand_build(True, all_pinned)
    partial_dx = dx_subcommand_build(True, pinned)
    unpinned_dx = dx_subcommand_build(True, unpinned)
    root_dx = dx_subcommand_build(False, all_pinned)
    python_root = plan_root([_mod("app", True, assets = [_tag(name = "yamllint", os = "macos", cpu = "aarch64")])], tools = ["dx"] + sorted(PYTHON_BUNDLE_TOOLS))
    python_mirror = [a for tool, assets in sorted(plan_python_tools("1.2.3", {}, URL_TEMPLATE, python_root.overrides).items()) for a in assets if a.repo]
    pinned_targets = build_targets(pinned_build)
    unpinned_targets = build_targets(unpinned_build)
    source_targets = build_targets(alias_build(SOURCE_LABEL))
    tree_sitter_targets = build_targets(tree_sitter_build)
    tree_sitter_mac_targets = build_targets(tree_sitter_mac_build)
    julia_internal_targets = build_targets(julia_internal_build)
    pcov_targets = build_targets(pcov_build)
    source_native_targets = build_targets(source_native)
    runtime_targets = build_targets(runtime_build)
    python_targets = build_targets(python_build)
    python_unpinned_targets = build_targets(python_unpinned_build)
    consumer_pinned_targets = build_targets(consumer_pinned)
    flatc_targets = build_targets(flatc_build)
    native_targets = build_targets(native_build)
    source_haskell_targets = build_targets(source_haskell)
    pinned_haskell_targets = build_targets(pinned_haskell_build)
    source_jars_targets = build_targets(source_jars)
    pinned_jars_targets = build_targets(pinned_jars_build)
    all_jars_targets = build_targets(all_jars_build)
    launcher_targets = build_targets(launcher_build)
    go_targets = build_targets(go_build)
    consumer_dx_targets = build_targets(consumer_dx)
    partial_dx_targets = build_targets(partial_dx)
    root_dx_targets = build_targets(root_dx)
    all_pinned_strings = build_strings(all_pinned_build)
    return [
        expect_contains("the registry lists tree-sitter for fill_pins", registry_lines(), "tree_sitter windows_arm64 dx-tree-sitter-windows-arm64.dll"),
        expect_contains("the registry lists the Intel Mac tree-sitter", registry_lines(), "tree_sitter_dylib macos_x86_64 dx-tree-sitter-macos-x86_64.so"),
        expect_equal("a pinned Intel Mac tree-sitter keeps the loaded file name", _actual(tree_sitter_mac_targets, "tree_sitter_dylib")[":native_macos_x86_64"], "@dx_tree_sitter_dylib_prebuilt_macos_x86_64//file:libtree-sitter.dylib"),
        expect_equal("a pinned tree-sitter selects the downloaded file", _actual(tree_sitter_targets, "tree_sitter")[":native_windows_aarch64"], "@dx_tree_sitter_prebuilt_windows_aarch64//file:tree-sitter.dll"),
        expect_equal("a library gets no native_binary", _of_kind(tree_sitter_targets, "native_binary"), []),
        expect_false("a library-only hub loads no native_binary", _NATIVE_BINARY_BZL in _loads(tree_sitter_build)),
        expect_equal("a pinned tree-sitter builds from source elsewhere", _actual(tree_sitter_targets, "tree_sitter")["//conditions:default"], "@jvm_tree_sitter//:tree-sitter.dll"),
        expect_equal("an unpinned tree-sitter-pkl aliases its source", _actual(tree_sitter_targets, "tree_sitter_pkl"), "@jvm_tree_sitter_pkl//:tree-sitter-pkl.dll"),
        expect_equal("a tree-sitter download keeps the loaded file name", tree_sitter_windows_arm.exe, "tree-sitter.dll"),
        expect_false("a tree-sitter download is not executable", tree_sitter_windows_arm.executable),
        expect_true("a native tool download is executable", topiary_windows_arm.executable),
        expect_equal("a root asset may name tree-sitter", tree_sitter_root.overrides.keys(), ["tree_sitter"]),
        expect_contains("downloads.bzl lists a pinned julia-internal", downloads_bzl(julia_internal), '"julia_internal": ["linux_x86_64"],'),
        expect_contains("downloads.bzl is empty with nothing pinned", downloads_bzl(plan_native_tools("1.2.3", {}, URL_TEMPLATE, {})), "DOWNLOADED = {}\n"),
        expect_contains("downloads.bzl keys use @platforms spelling", downloads_bzl(pcov), '"pcov": ["linux_x86_64", "macos_aarch64"],'),
        expect_equal("a pinned julia-internal selects the downloaded file", _actual(julia_internal_targets, "julia_internal")[":native_linux_x86_64"], "@dx_julia_internal_prebuilt_linux_x86_64//file:libjulia-internal.so"),
        expect_equal("a pinned pcov selects the downloaded file", _actual(pcov_targets, "pcov")[":native_linux_x86_64"], "@dx_pcov_prebuilt_linux_x86_64//file:pcov.so"),
        expect_equal("a pinned pcov builds from source elsewhere", _actual(pcov_targets, "pcov")["//conditions:default"], "@dx_php_pcov//:pcov.so"),
        expect_equal("pcov gets no native_binary", _of_kind(pcov_targets, "native_binary"), []),
        expect_equal("a pcov download keeps the loaded file name", pcov_linux.exe, "pcov.so"),
        expect_false("a pcov download is not executable", pcov_linux.executable),
        expect_equal("an unpinned runtime builds from source", _actual(source_native_targets, "runtime"), "@rules_dx//cli/runtime:dx_runtime"),
        expect_equal("a pinned runtime selects its target platform", _actual(runtime_targets, "runtime")[":native_linux_x86_64"], ":runtime_linux_x86_64"),
        expect_equal("a pinned windows runtime runs its download", _binary(runtime_targets, "runtime_windows_x86_64"), ("@dx_runtime_prebuilt_windows_x86_64//file:runtime.exe", "windows_x86_64/runtime.exe")),
        expect_equal("an unpinned runtime platform builds from source", _actual(runtime_targets, "runtime")["//conditions:default"], "@rules_dx//cli/runtime:dx_runtime"),
        expect_equal("an unpinned windows arm64 runtime takes no x86_64 download", [a.repo for a in runtime["runtime"] if a.key == "windows_aarch64"], [""]),
        expect_false("an unpinned windows arm64 runtime builds from source", "runtime_windows_aarch64" in runtime_targets),
        expect_equal("a root asset may name the runtime", runtime_root.overrides.keys(), ["runtime"]),
        expect_equal("an unpinned ldoc_main builds from source", _actual(source_native_targets, "ldoc_main"), "@rules_dx//tools/docs/lua:ldoc_main"),
        expect_equal("an unpinned msvc_link builds from source", _actual(source_native_targets, "msvc_link"), "@rules_dx//rust/private/tools/msvc_paths:msvc_link"),
        expect_contains("the registry lists each python tool for fill_pins", registry_lines(), "cfn_lint windows_arm64 dx-cfn-lint-windows-arm64.tar.gz"),
        expect_false("a python tool is no native tool", "yamllint" in NATIVE_TOOLS),
        expect_equal("a jar tool is no native tool", [t for t in JAR_TOOLS if t in NATIVE_TOOLS], []),
        expect_equal("every tool is native, a jar, a python bundle or planned by name", sorted([t for t in TOOLS if t not in NATIVE_TOOLS + JAR_TOOLS + PYTHON_BUNDLE_TOOLS.keys()]), ["dx", "gazelle", "go"]),
        expect_equal("a tool asset defaults from its name", asset_name("ldoc_main", "linux_x86_64"), "dx-ldoc-main-linux-x86_64"),
        expect_equal("a pinned python tool is one archive repo per platform", [a.repo for a in python_assets["yamllint"] if a.repo], ["dx_yamllint_prebuilt_linux_x86_64", "dx_yamllint_prebuilt_windows_aarch64", "dx_yamllint_prebuilt_windows_x86_64"]),
        expect_equal("a python tool downloads its own registry asset", [a.url for a in python_assets["sqlfluff"] if a.key == "linux_x86_64"], [URL_TEMPLATE.format(version = "1.2.3", asset = "dx-sqlfluff-linux-x86_64.tar.gz")]),
        expect_equal("an unreleased platform pins no archive", [a.repo for a in python_assets["ansible_lint_tool"] if a.key == "windows_aarch64"], []),
        expect_true("a pinned bundle loads the bundle rules", "@rules_dx//cli/prebuilt:bundle.bzl" in _loads(python_build)),
        expect_false("an unpinned bundle loads no bundle rules", "@rules_dx//cli/prebuilt:bundle.bzl" in _loads(python_unpinned_build)),
        expect_equal("a pinned python tool links its own archive", (python_targets["python_tools_yamllint_linux_x86_64"].kind, python_targets["python_tools_yamllint_linux_x86_64"].kwargs["srcs"]), ("dx_bundle_tree", ["@dx_yamllint_prebuilt_linux_x86_64//:files"])),
        expect_equal("a python tool runs from its own archive", (python_targets["python_tool_yamllint_linux_x86_64"].kind, python_targets["python_tool_yamllint_linux_x86_64"].kwargs["launcher"], python_targets["python_tool_yamllint_linux_x86_64"].kwargs["tree"]), ("dx_bundle_tool", "bin/yamllint", ":python_tools_yamllint_linux_x86_64")),
        expect_equal("pinning one python tool links no other archive", _repo_labels(yamllint_only, "dx_cfn_lint_prebuilt_"), []),
        expect_equal("pinning one python tool leaves the others on source", _actual(build_targets(yamllint_only), "python_tool_cfn_lint"), "@rules_dx//core/quality/tools/python:cfn_lint"),
        expect_equal("each python platform gets one config_setting", _declared(python_build, "python_linux_x86_64"), ["config_setting"]),
        expect_equal("a python tool selects its bundle on the platform it runs on", _actual(python_targets, "python_tool_yamllint")[":python_linux_x86_64"], ":python_tool_yamllint_linux_x86_64"),
        expect_equal("a pinned python tool is unavailable elsewhere", _actual(python_targets, "python_tool_yamllint")["//conditions:default"], ":python_tool_yamllint_unavailable"),
        expect_equal("the unavailable stub names the tool", (python_targets["python_tool_ansible_lint_tool_unavailable"].kind, python_targets["python_tool_ansible_lint_tool_unavailable"].kwargs["tool"]), ("dx_unavailable_tool", "ansible_lint")),
        expect_equal("an unpinned bundle declares no unavailable stub", _of_kind(python_unpinned_targets, "dx_unavailable_tool"), []),
        expect_equal("a linux launcher is a shell script", python_targets["python_tool_sqlfluff_linux_x86_64"].kwargs["launcher"], "bin/sqlfluff"),
        expect_equal("a windows launcher is a cmd script", python_targets["python_tool_sqlfluff_windows_x86_64"].kwargs["launcher"], "bin/sqlfluff.cmd"),
        expect_false("a tool unreleased for a platform has no archive tool there", "python_tool_ansible_lint_tool_windows_aarch64" in python_targets),
        expect_equal("a tool released for a platform serves its archive", _actual(python_targets, "python_tool_yamllint")[":python_windows_aarch64"], ":python_tool_yamllint_windows_aarch64"),
        expect_equal("every python tool has a hub alias", [n for n in PYTHON_BUNDLE_TOOLS if "python_tool_" + n not in python_unpinned_targets], []),
        expect_equal("an asset override pins one python tool for its platform", [(a.repo, a.url) for a in python_mirror], [("dx_yamllint_prebuilt_macos_aarch64", "https://mirror/dx")]),
        expect_equal("windows arm64 runs the x86_64 deadnix", [a.repo for a in release_tools["deadnix"] if a.key == "windows_aarch64"], ["dx_deadnix_prebuilt_windows_x86_64"]),
        expect_equal("a pinned kcov selects its linux download", _actual(build_targets(release_tools_build), "kcov")[":native_linux_aarch64"], ":kcov_linux_aarch64"),
        expect_equal("kcov plans only linux", [a.key for a in release_tools["kcov"]], ["linux_aarch64", "linux_x86_64"]),
        expect_equal("an unpinned deadnix builds from source", _actual(source_native_targets, "deadnix"), "@rules_dx//rust/private/quality/tools:deadnix_source"),
        expect_equal("an unpinned selene builds from source", _actual(source_native_targets, "selene"), "@rules_dx//rust/private/quality/tools:selene_source"),
        expect_equal("an unpinned nixfmt builds from source", _actual(source_native_targets, "nixfmt"), "@rules_dx//core/quality/tools/nixfmt/bin:nixfmt_source"),
        expect_equal("an unpinned kcov builds from source", _actual(source_native_targets, "kcov"), "@rules_dx//tools/coverage/kcov:kcov"),
        expect_equal("a consumer hub with no kcov pin serves no kcov", _actual(build_targets(consumer_source), "kcov"), "@rules_dx//tools/coverage/kcov:none"),
        expect_false("a consumer hub never names the kcov source build", "@rules_dx//tools/coverage/kcov:kcov" in build_strings(consumer_source) + build_strings(consumer_pinned)),
        expect_equal("a pinned consumer kcov serves no kcov on other platforms", _actual(consumer_pinned_targets, "kcov")["//conditions:default"], "@rules_dx//tools/coverage/kcov:none"),
        expect_equal("a consumer hub builds deadnix from source", _actual(consumer_pinned_targets, "deadnix")["//conditions:default"], "@rules_dx//rust/private/quality/tools:deadnix_source"),
        expect_equal("every dev source fallback is a native tool", [t for t in DEV_SOURCE_FALLBACK if t not in NATIVE_TOOLS], []),
        expect_equal("a pinned code generator runs its download", _binary(flatc_targets, "flatc_linux_x86_64"), ("@dx_flatc_prebuilt_linux_x86_64//file:flatc", "linux_x86_64/flatc")),
        expect_equal("an unpinned code generator platform builds from source", _actual(flatc_targets, "flatc")["//conditions:default"], "@dx_flatbuffers//:flatc"),
        expect_equal("a code generator with no pins builds from source", _actual(flatc_targets, "capnp"), "@dx_capnproto//src/capnp:capnp_tool"),
        expect_equal("the root hub aliases the source code generators", _actual(source_native_targets, "thrift"), "@dx_thrift//:thrift_compiler"),
        expect_equal("a root asset may name a code generator", flatc_root.overrides.keys(), ["flatc"]),
        expect_equal("topiary assets are named for their platform", [asset_name("topiary", k) for k in TOOLS["topiary"].platforms if asset_name("topiary", k) == "dx-topiary-" + k.partition("_")[0] + "-" + k.partition("_")[2]], [asset_name("topiary", k) for k in TOOLS["topiary"].platforms]),
        expect_contains("the registry lists progenitor for fill_pins", registry_lines(), "progenitor macos_arm64 dx-progenitor-macos-arm64"),
        expect_equal("an unpinned native tool plans no windows arm64", [a.key for a in plan_native_tools("1.2.3", {}, URL_TEMPLATE, {})["topiary"] if a.key == "windows_aarch64"], []),
        expect_equal("windows arm64 runs the x86_64 topiary", topiary_windows_arm.repo, "dx_topiary_prebuilt_windows_x86_64"),
        expect_equal("windows arm64 selects the shared download", _binary(native_targets, "topiary_windows_aarch64"), ("@dx_topiary_prebuilt_windows_x86_64//file:topiary.exe", "windows_aarch64/topiary.exe")),
        expect_equal("a pinned native tool selects on the exec platform", _actual(native_targets, "topiary")[":native_linux_x86_64"], ":topiary_linux_x86_64"),
        expect_equal("an unpinned native platform builds from source", _actual(native_targets, "topiary")["//conditions:default"], "@rules_dx//rust/private/quality/tools:topiary_source"),
        expect_equal("an unpinned native tool builds from source", _actual(native_targets, "progenitor"), "@rules_dx//rust/private/quality/tools:progenitor_source"),
        expect_equal("native tools share one config_setting per platform", _declared(native_build, "native_linux_x86_64"), ["config_setting"]),
        expect_equal("the native hub loads native_binary once", [label for label in _loads(native_build) if label == _NATIVE_BINARY_BZL], [_NATIVE_BINARY_BZL]),
        expect_equal("a source hub selects no native download", _repo_labels(source_native, "dx_topiary_prebuilt_"), []),
        expect_true("a pinned native tool loads native_binary", _NATIVE_BINARY_BZL in _loads(with_native_tools(alias_build(SOURCE_LABEL), native))),
        expect_equal("haskell assets are named for their tool and platform", [asset_name(t, k) for t in ["hpc_lcov", "weeder"] for k in TOOLS[t].platforms if not asset_name(t, k).startswith("dx-" + t.replace("_", "-") + "-")], []),
        expect_contains("the registry lists the haskell tools for fill_pins", registry_lines(), "weeder macos_arm64 dx-weeder-macos-arm64"),
        expect_equal("hpc_lcov runs on the target platform", TOOLS["hpc_lcov"].role, "target"),
        expect_equal("weeder runs on the exec platform", TOOLS["weeder"].role, "exec"),
        expect_equal("hackage tool assets", [asset_name(t, k) for t in ["hlint", "ormolu"] for k in TOOLS[t].platforms], ["dx-hlint-linux-arm64", "dx-hlint-macos-arm64", "dx-ormolu-linux-arm64"]),
        expect_equal("hackage tools run on the exec platform", [TOOLS[t].role for t in ["hlint", "ormolu"]], ["exec", "exec"]),
        expect_equal("an unpinned hackage tool builds from source", _actual(source_haskell_targets, "hlint"), "@rules_dx//haskell/private/tools/hlint/bin:source"),
        expect_equal("ormolu builds from its source alias", _actual(source_haskell_targets, "ormolu"), "@rules_dx//haskell/private/tools/ormolu/bin:source"),
        expect_equal("hackage tools plan no windows arm64", [a.key for t in ["hlint", "ormolu"] for a in plan_native_tools("1.2.3", {t: {k: _HASH for k in TOOLS[t].platforms}}, URL_TEMPLATE, {})[t] if a.key == "windows_aarch64"], []),
        expect_equal("an unpinned haskell tool builds from source", _actual(source_haskell_targets, "weeder"), "@rules_dx//haskell/private/tools/weeder/bin:source"),
        expect_equal("a source hub downloads no haskell tool", _repo_labels(source_haskell, "dx_weeder_prebuilt_"), []),
        expect_equal("windows arm64 takes the x86_64 haskell download", weeder_windows_arm.repo, "dx_weeder_prebuilt_windows_x86_64"),
        expect_equal("windows arm64 runs the x86_64 exe", weeder_windows_arm.exe, "weeder.exe"),
        expect_equal("a pinned haskell tool selects its platform", _actual(pinned_haskell_targets, "weeder")[":native_linux_aarch64"], ":weeder_linux_aarch64"),
        expect_equal("windows arm64 runs the shared haskell download", _binary(pinned_haskell_targets, "weeder_windows_aarch64"), ("@dx_weeder_prebuilt_windows_x86_64//file:weeder.exe", "windows_aarch64/weeder.exe")),
        expect_equal("an unpinned haskell platform builds from source", _actual(pinned_haskell_targets, "weeder")["//conditions:default"], "@rules_dx//haskell/private/tools/weeder/bin:source"),
        expect_true("a pinned haskell hub loads native_binary", _NATIVE_BINARY_BZL in _loads(pinned_haskell_build)),
        expect_equal("native_binary is loaded once", [label for label in _loads(with_native_tools(pinned_build, pinned_haskell)) if label == _NATIVE_BINARY_BZL], [_NATIVE_BINARY_BZL]),
        expect_equal("an unpinned haskell tool downloads nothing", _repo_labels(pinned_haskell_build, "dx_hpc_lcov_prebuilt_"), []),
        expect_equal("a jar is one any asset", [t for t in JAR_TOOLS if len(TOOLS[t].platforms) != 1 or not asset_name(t, TOOLS[t].platforms[0]).endswith("-any.jar")], []),
        expect_contains("the registry lists the jars for fill_pins", registry_lines(), "javac_check any dx-javac-check-any.jar"),
        expect_equal("a pinned jar downloads its release", javac.url, "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-javac-check-any.jar"),
        expect_equal("unpinned jars download nothing", [j.tool for j in pinned_jars if j.tool != "javac_check" and j.repo], []),
        expect_equal("an unpinned jar tool builds from source", _actual(source_jars_targets, "scalac_check"), "@rules_dx//java/private/quality/tools/scalac_check"),
        expect_equal("a source hub loads no java rules", [label for label in _loads(source_jars) if label.startswith("@rules_java//")], []),
        expect_equal("an unpinned jar tool aliases its source deploy jar", _actual(source_jars_targets, "maven_resolver_deploy.jar"), "@rules_dx//java/private/tools/lock:resolver_deploy.jar"),
        expect_equal("a pinned jar tool aliases its download as the deploy jar", _prebuilt_mode(_actual(pinned_jars_targets, "javac_check_deploy.jar")), "@dx_prebuilt_javac_check//file:dx-javac-check-any.jar"),
        expect_equal("a pinned jar hub loads the java rules first", _loads(pinned_jars_build)[0], "@rules_java//java:defs.bzl"),
        expect_equal("a pinned jar is imported", (pinned_jars_targets["javac_check_jar"].kind, pinned_jars_targets["javac_check_jar"].kwargs["jars"]), ("java_import", ["@dx_prebuilt_javac_check//file:dx-javac-check-any.jar"])),
        expect_equal("a pinned jar runs its main class", (pinned_jars_targets["javac_check_jvm"].kind, pinned_jars_targets["javac_check_jvm"].kwargs["main_class"]), ("java_binary", "dx.quality.javac.JavacMain")),
        expect_equal("the javac check jar runs with the heap cap and the Error Prone module flags", javac.jvm_flags, JVM_CHECK_HEAP_FLAGS + ERROR_PRONE_JVM_FLAGS),
        expect_equal("a pinned jar writes its jvm flags", pinned_jars_targets["javac_check_jvm"].kwargs["jvm_flags"], JVM_CHECK_HEAP_FLAGS + ERROR_PRONE_JVM_FLAGS),
        expect_equal("a pinned jar tool aliases its java_binary", _prebuilt_mode(_actual(pinned_jars_targets, "javac_check")), ":javac_check_jvm"),
        expect_equal("every pinned jar tool runs a suffixed java_binary", [t for t in JAR_TOOLS if t + "_jvm" not in all_jars_targets or all_jars_targets[t + "_jvm"].kind != "java_binary"], []),
        expect_equal("no pinned jar tool declares a deploy jar for its java_binary", [t for t in JAR_TOOLS if t + "_jvm_deploy.jar" in all_jars_targets], []),
        expect_equal("a pinned jar reaches its source only in source mode", _aliases_reaching(pinned_jars_targets, [TOOLS["javac_check"].source, "@rules_dx" + deploy_jar("javac_check")]), []),
        expect_equal("pins.bzl is schema 1", SCHEMA, 1),
        expect_equal("pins name only registry tools and platforms", [(t, k) for t, by_key in PINS.items() for k in by_key if t not in TOOLS or k not in TOOLS[t].platforms], []),
        expect_equal("pins are empty or a sha256", [(t, k) for t, by_key in PINS.items() for k, v in by_key.items() if not is_sha256(v)], []),
        expect_equal("dx assets keep their release names", [asset_name("dx", k) for k in TOOLS["dx"].platforms], ["dx-linux-arm64", "dx-linux-x86_64", "dx-macos-arm64", "dx-macos-x86_64", "dx-windows-arm64", "dx-windows-x86_64"]),
        expect_contains("the registry lists gazelle for fill_pins", registry_lines(), "gazelle windows_x86_64 dx-gazelle-windows-x86_64"),
        expect_equal("a fallback takes the x86_64 download", windows_arm.repo, "dx_prebuilt_windows_x86_64"),
        expect_equal("a fallback keeps its own platform", windows_arm.key, "windows_aarch64"),
        expect_equal("a fallback platform runs the shared download", _binary(pinned_targets, "dx_windows_aarch64"), ("@dx_prebuilt_windows_x86_64//file:dx.exe", "windows_aarch64/dx.exe")),
        expect_true("the version is semver", len(DX_VERSION.split(".")) == 3),
        expect_contains("the url names the version tag", URL_TEMPLATE, "/download/v{version}/{asset}"),
        expect_equal("repo names", windows.repo, "dx_prebuilt_windows_x86_64"),
        expect_equal("unpinned assets get no repo", [a.key for a in unpinned if a.repo], []),
        expect_equal("unpinned assets get no url", [a.key for a in unpinned if a.url], []),
        expect_equal("a pinned asset downloads its release", linux.url, "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-linux-x86_64"),
        expect_equal("a pinned asset keeps its hash", linux.sha256, _HASH),
        expect_equal("linux runs dx", linux.exe, "dx"),
        expect_equal("windows runs dx.exe", windows.exe, "dx.exe"),
        expect_equal("an override replaces the url", mirror.url, "https://mirror/dx"),
        expect_equal("an override pins its hash", mirror.repo, "dx_prebuilt_macos_aarch64"),
        expect_equal("a new asset takes its platform", riscv.key, "linux_riscv64"),
        expect_equal("the hub selects a platform", _actual(pinned_targets, "dx")[":linux_x86_64"], ":dx_linux_x86_64"),
        expect_equal("the hub runs the download", _binary(pinned_targets, "dx_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/dx")),
        expect_equal("windows keeps .exe", pinned_targets["dx_windows_x86_64"].kwargs["out"], "windows_x86_64/dx.exe"),
        expect_equal("other platforms fail", _actual(pinned_targets, "dx")["//conditions:default"], ":unsupported"),
        expect_contains("the failure names the remedies", pinned_targets["unsupported"].kwargs["message"], "--@rules_dx//config:prebuilt=false, which requires Rust and C toolchains"),
        expect_contains("the failure lists supported platforms", pinned_targets["unsupported"].kwargs["message"], "linux x86_64, macos aarch64"),
        expect_equal("a release with no pins builds dx from source", unpinned_build, alias_build(SOURCE_LABEL)),
        expect_equal("an unpinned asset builds dx from source", _actual(pinned_targets, "dx")[":linux_aarch64"], "@rules_dx//cli/cli:dx"),
        expect_equal("an unpinned asset downloads nothing", _repo_labels(pinned_build, "dx_prebuilt_linux_aarch64"), []),
        expect_equal("a fully pinned hub reaches the source dx and tools only in source mode", _aliases_reaching(build_targets(all_pinned_build), [SOURCE_LABEL] + SOURCE_TOOLS.values()), []),
        expect_equal("a pinned platform runs dx as the runner", _actual(pinned_targets, "quality_runner")[":linux_x86_64"], ":quality_runner_linux_x86_64"),
        expect_equal("the runner is the downloaded dx", _binary(pinned_targets, "quality_runner_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/quality_runner")),
        expect_equal("a windows tool keeps .exe", pinned_targets["quality_notebook_windows_x86_64"].kwargs["out"], "windows_x86_64/quality_notebook.exe"),
        expect_equal("the rule helpers are the downloaded dx", _binary(pinned_targets, "env_shard_writer_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/env_shard_writer")),
        expect_equal("a windows rule helper keeps .exe", pinned_targets["codegen_shard_writer_windows_x86_64"].kwargs["out"], "windows_x86_64/codegen_shard_writer.exe"),
        expect_equal("the coverage collector is the downloaded dx", _binary(pinned_targets, "collect_native_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/collect_native")),
        expect_equal("the lsp driver is the downloaded dx", _binary(pinned_targets, "lsp_check_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/lsp_check")),
        expect_equal("the deploy tool is the downloaded dx", _binary(pinned_targets, "deploy_tool_linux_x86_64"), ("@dx_prebuilt_linux_x86_64//file:dx", "linux_x86_64/deploy_tool")),
        expect_equal("an unpinned hub aliases the source deploy tool", _actual(unpinned_targets, "deploy_tool"), "@rules_dx//deploy/private:deploy_tool"),
        expect_equal("an unpinned hub aliases the source shard writers", _actual(unpinned_targets, "codegen_shard_writer"), "@rules_dx//cli/codegen_shard:codegen_shard_writer"),
        expect_equal("an unpinned platform builds the tool from source", _actual(pinned_targets, "quality_markdown")[":linux_aarch64"], "@rules_dx//core/quality/markdown:quality_markdown"),
        expect_equal("the root hub aliases the source runner", _actual(source_targets, "quality_runner"), "@rules_dx//core/quality/runner:quality_runner"),
        expect_equal("an unpinned hub aliases the source notebook tool", _actual(unpinned_targets, "quality_notebook"), "@rules_dx//core/quality/notebook:quality_notebook"),
        expect_equal("an unpinned bundle aliases the python quality tools", _actual(python_unpinned_targets, "python_tool_yamllint"), "@rules_dx//core/quality/tools/python:yamllint"),
        expect_equal("the consumer hub loads nothing from rules_rust", [label for label in all_pinned_strings if label.startswith("@rules_rust")], []),
        expect_equal("the root hub aliases the source dx", _actual(source_targets, "dx"), "@rules_dx//cli/cli:dx"),
        expect_contains("a non-root module cannot set tags", middle.error, "only the root module may set asset tags; middle sets them"),
        expect_contains("a bad sha names its asset", badsha.error, 'dx_prebuilt.asset(name = "dx", os = "linux", cpu = "x86_64"): sha256 must be 64 lowercase hex digits'),
        expect_contains("an asset name is the tool", badname.error, 'name is one of the tools ["dx"]'),
        expect_contains("cpu uses @platforms spelling", badcpu.error, "cpu one of"),
        expect_contains("one asset per os and cpu", twice.error, "a second asset for the same os and cpu"),
        expect_equal("a jar asset takes any os and cpu", (jar_root.error, jar_root.overrides["javac_check"].keys()), ("", ["any"])),
        expect_contains("a jar asset rejects a native os", jar_linux.error, 'dx_prebuilt.asset(name = "javac_check", os = "linux", cpu = "x86_64"): a jar tool takes os = "any" and cpu = "any"'),
        expect_contains("a native asset rejects any", dx_any.error, "os must be one of"),
        expect_equal("an overridden jar keeps its asset and downloads the override", (overridden_javac.asset, overridden_javac.repo, overridden_javac.url), ("dx-javac-check-any.jar", "dx_prebuilt_javac_check", "https://mirror/dx")),
        expect_true("rules_dx as root builds from source", rooted.root),
        expect_false("a consumer root is not rules_dx", pinned_root.root),
        expect_equal("a root asset is an override", pinned_root.overrides["dx"].keys(), ["linux_x86_64"]),
        expect_equal("a root launcher asset overrides only the launcher", sorted(launcher_root.overrides.keys()), ["dx", "launcher"]),
        expect_equal("the launcher is a target-platform asset", TOOLS["launcher"].role, "target"),
        expect_equal("launcher assets are named for their platform", [asset_name("launcher", k) for k in TOOLS["launcher"].platforms if not asset_name("launcher", k).startswith("dx-launcher-")], []),
        expect_equal("the root hub builds the launcher from source", _actual(source_native_targets, "launcher"), "@rules_dx//cli/launcher:exec_launcher"),
        expect_equal("an unpinned consumer hub builds the launcher from source", _actual(build_targets(consumer_source), "launcher"), "@rules_dx//cli/launcher:exec_launcher"),
        expect_equal("the hub serves the launcher once", _declared(both_build, "launcher"), ["alias"]),
        expect_equal("a pinned launcher runs its download", _binary(launcher_targets, "launcher_linux_x86_64"), ("@dx_launcher_prebuilt_linux_x86_64//file:launcher", "linux_x86_64/launcher")),
        expect_equal("a windows launcher keeps .exe", launcher_targets["launcher_windows_x86_64"].kwargs["out"], "windows_x86_64/launcher.exe"),
        expect_equal("the launcher selects its platform", _actual(launcher_targets, "launcher")[":native_linux_x86_64"], ":launcher_linux_x86_64"),
        expect_equal("other targets build the launcher from source", _actual(launcher_targets, "launcher")["//conditions:default"], "@rules_dx//cli/launcher:exec_launcher"),
        expect_equal("android and ios have no launcher download", [a.key for a in launchers["launcher"] if a.os in ["android", "ios"]], []),
        expect_equal("an unpinned launcher platform downloads nothing", _repo_labels(launcher_build, "dx_launcher_prebuilt_linux_aarch64"), []),
        expect_equal("a valid root has no error", pinned_root.error, ""),
        expect_equal("a release builds dx-go for every platform", sorted([line.split(" ")[1] for line in registry_lines() if line.startswith("go ")]), sorted(TOOLS["go"].platforms)),
        expect_equal("an unpinned go downloads only its overrides", [a.key for a in go_assets if a.repo], ["linux_x86_64"]),
        expect_equal("a go override downloads dx-go", go_linux.repo, "dx_go_prebuilt_linux_x86_64"),
        expect_equal("a pinned windows arm64 downloads its own dx-go", go_windows_arm.repo, "dx_go_prebuilt_windows_aarch64"),
        expect_equal("a go override declares its download", _binary(go_targets, "dx_golint_linux_x86_64"), ("@dx_go_prebuilt_linux_x86_64//file:dx-go", "linux_x86_64/dx_golint")),
        expect_equal("a go tool selects its download", _actual(go_targets, "dx_gotype")[":linux_x86_64"], ":dx_gotype_linux_x86_64"),
        expect_equal("other platforms build the go tool from source", _actual(go_targets, "dx_gotype")["//conditions:default"], GO_TOOLS["dx_gotype"]),
        expect_equal("an unpinned dx next to pinned go tools builds from source on every platform", _actual(go_targets, "dx"), SOURCE_LABEL),
        expect_equal("an unpinned hub aliases the source go tools", _actual(unpinned_targets, "dx_golint"), "@rules_dx//go/private/tools/analysis/dx_go:dx_golint"),
        expect_equal("the root hub aliases the source go tools", _actual(source_targets, "dx_modfmt"), "@rules_dx//go/private/tools/analysis/dx_go:dx_modfmt"),
        expect_equal("the consumer dx package serves each subcommand and argv0 tool from the one dx asset", sorted([name for name in consumer_dx_targets if _prebuilt_mode(_actual(consumer_dx_targets, name)) == "//:dx"]), sorted(DX_SUBCOMMANDS | DX_ARGV0_TOOLS)),
        expect_equal("an unpinned consumer serves msvc_lib from its own binary", _actual(build_targets(unpinned_dx), "msvc_lib"), "@rules_dx//rust/private/tools/msvc_paths:msvc_lib"),
        expect_false("an unpinned consumer never aliases the hub dx", "//:dx" in build_strings(unpinned_dx)),
        expect_equal("a partly pinned consumer serves msvc_lib from dx where pinned", _actual(partial_dx_targets, "msvc_lib")["//:windows_x86_64"], "//:dx"),
        expect_equal("a partly pinned consumer serves msvc_lib from its own binary elsewhere", _actual(partial_dx_targets, "msvc_lib")["//conditions:default"], "@rules_dx//rust/private/tools/msvc_paths:msvc_lib"),
        expect_equal("a consumer argv0 tool aliases the hub dx", _prebuilt_mode(_actual(consumer_dx_targets, "ghc_musl")), "//:dx"),
        expect_equal("a root argv0 tool aliases its own binary", _actual(root_dx_targets, "ghc_musl"), "@rules_dx//haskell/private/tools/ghc_musl:ghc_musl_tool"),
        expect_equal("a consumer subcommand aliases the hub dx", _prebuilt_mode(_actual(consumer_dx_targets, "lua_lock")), "//:dx"),
        expect_equal("a root subcommand aliases its own binary", _actual(root_dx_targets, "lua_lock"), "@rules_dx//lua/private/tools/lock:lua_lock"),
        expect_equal("the root dx package names every subcommand and argv0 tool binary", [label for name, label in (DX_SUBCOMMANDS | DX_ARGV0_TOOLS).items() if _actual(root_dx_targets, name) != label], []),
        expect_false("the root dx package never aliases the hub dx", "//:dx" in build_strings(root_dx)),
    ]

def _launcher_checks():
    pins = {"launcher": {"linux_x86_64": _HASH}}
    rooted = launcher_hub("php_launcher", [_mod("rules_dx", True)], pins)
    pinned = launcher_hub("php_launcher", [_mod("app", True), _mod("rules_dx", False)], pins)
    return [
        expect_equal("the rules_dx root launcher hub aliases the source launcher", _actual(build_targets(rooted.build), "launcher"), "@rules_dx//cli/launcher:exec_launcher"),
        expect_equal("the rules_dx root launcher hub downloads nothing", [a.repo for a in rooted.assets if a.repo], []),
        expect_equal("a pinned launcher hub runs its own download", _binary(build_targets(pinned.build), "launcher_linux_x86_64"), ("@php_launcher_linux_x86_64//file:launcher", "linux_x86_64/launcher")),
        expect_equal("a pinned launcher hub selects its download", _actual(build_targets(pinned.build), "launcher")[":native_linux_x86_64"], ":launcher_linux_x86_64"),
        expect_equal("a pinned launcher hub downloads under its own name", [a.repo for a in pinned.assets if a.repo], ["php_launcher_linux_x86_64"]),
        expect_equal("a pinned launcher hub builds the source launcher in source mode", _actual(build_targets(pinned.build), "launcher")["//conditions:default"], "@rules_dx//cli/launcher:exec_launcher"),
        expect_equal("a pinned launcher platform matches only with prebuilt tools", build_targets(pinned.build)["native_linux_x86_64"].kwargs["flag_values"], {"@rules_dx//config:prebuilt": "true"}),
    ]

_EVERY_TOOL = ["dx", "go"] + NATIVE_TOOLS + JAR_TOOLS + sorted(PYTHON_BUNDLE_TOOLS)

_EVERY_PIN = {tool: {key: _HASH for key in TOOLS[tool].platforms} for tool in TOOLS}

def _plan(mods):
    return plan_root(mods, tools = _EVERY_TOOL)

_EVERY_PREBUILT = {tool: {"release": tool + "-1a2b", "sha256": {key: _HASH for key in TOOLS[tool].platforms}} for tool in PREBUILT_TOOLS}

def _hub(mods, prebuilt = _EVERY_PREBUILT):
    return plan_hub(_plan(mods), "1.2.3", _EVERY_PIN, URL_TEMPLATE, read_prebuilt(prebuilt))

def _repos(hub):
    return [a.repo for a in hub.downloads + hub.jars + hub.bundles]

_HOSTS = RELEASE_HOSTS

def _served(name, assets, host):
    branches, default = python_tool_select(name, assets)
    return {condition: label for condition, label in branches}.get(":python_" + host, default)

def _python_checks():
    plan = _plan([_mod("app", True), _mod("rules_dx", False)])
    build = plan_hub(plan, "1.2.3", _EVERY_PIN, URL_TEMPLATE, read_prebuilt(_EVERY_PREBUILT)).files["BUILD.bazel"]
    python_tools = plan_python_tools("1.2.3", release_pins(plan, _EVERY_PIN), URL_TEMPLATE, plan.overrides)
    targets = build_targets(build)
    served = {(name, host): _served(name, assets, host) for name, assets in python_tools.items() for host in _HOSTS}
    return [
        expect_equal("a consumer serves a python tool from source on no host", [key for key, label in served.items() if label == PYTHON_BUNDLE_TOOLS[key[0]].source], []),
        expect_equal(
            "a consumer serves each python tool its archive or its unavailable stub on every host",
            sorted([key for key, label in served.items() if label not in [":python_tool_{}_{}".format(key[0], key[1]), ":python_tool_{}_unavailable".format(key[0])]]),
            [],
        ),
        expect_equal("a consumer hub renders the python tool selects it plans", [name for name, assets in python_tools.items() if _actual(targets, "python_tool_" + name) != _branches(*python_tool_select(name, assets))], []),
        expect_equal("a consumer hub builds each python tool from its source in source mode", [name for name, tool in PYTHON_BUNDLE_TOOLS.items() if _actual(targets, "python_tool_" + name).get(FROM_SOURCE) != tool.source], []),
    ]

def _prebuilt_repos(hub):
    return sorted([repo for repo in _repos(hub) if [tool for tool in PREBUILT_TOOLS if repo.startswith(("dx_{}_prebuilt_".format(tool), "dx_prebuilt_" + tool))]])

def _hub_checks():
    consumer = _hub([_mod("app", True), _mod("rules_dx", False)])
    consumer_unpinned = _hub([_mod("app", True), _mod("rules_dx", False)], prebuilt = {})
    rooted = _hub([_mod("rules_dx", True)])
    rooted_unpinned = _hub([_mod("rules_dx", True)], prebuilt = {})
    rooted_with_asset = plan_root([_mod("rules_dx", True, assets = [_tag()])], tools = _EVERY_TOOL)
    rooted_downloads = {a.repo: a.url for a in rooted.downloads}
    rooted_jars = {j.repo: j.url for j in rooted.jars}
    overridden = _hub([_mod("app", True, assets = [_tag()]), _mod("rules_dx", False)])
    dx_assets = ["dx-linux-arm64", "dx-linux-x86_64", "dx-macos-arm64", "dx-macos-x86_64", "dx-windows-arm64", "dx-windows-x86_64"]
    return [
        expect_true("a consumer of filled pins downloads every tool", "dx_prebuilt_linux_x86_64" in _repos(consumer) and "dx_topiary_prebuilt_linux_x86_64" in _repos(consumer) and "dx_prebuilt_javac_check" in _repos(consumer)),
        expect_equal("a consumer takes no prebuilt tool from the version release", _prebuilt_repos(consumer_unpinned), []),
        expect_equal("rules_dx as root downloads nothing without prebuilt pins however full the release pins", _repos(rooted_unpinned), []),
        expect_equal("rules_dx as root downloads exactly the prebuilt tools", sorted(_repos(rooted)), _prebuilt_repos(rooted)),
        expect_equal("rules_dx as root downloads the prebuilt tools a consumer downloads", _prebuilt_repos(rooted), _prebuilt_repos(consumer)),
        expect_equal("a prebuilt tool downloads from its own release", rooted_downloads["dx_topiary_prebuilt_linux_x86_64"], "https://github.com/devhusdk/rules_dx/releases/download/topiary-1a2b/dx-topiary-linux-x86_64"),
        expect_equal("a prebuilt jar downloads from its own release", rooted_jars["dx_prebuilt_maven_resolver"], "https://github.com/devhusdk/rules_dx/releases/download/maven_resolver-1a2b/dx-maven-resolver-any.jar"),
        expect_equal("rules_dx as root aliases the source dx", _actual(build_targets(rooted.files["BUILD.bazel"]), "dx"), "@rules_dx//cli/cli:dx"),
        expect_equal("rules_dx as root ignores its own asset tags", rooted_with_asset.overrides, {}),
        expect_equal("a consumer's lock pins the dx binary of every platform", consumer.facts, {"1.2.3": {asset: _HASH for asset in dx_assets}}),
        expect_equal("a consumer's lock leaves out a dx binary its root module replaces", overridden.facts, {"1.2.3": {asset: _HASH for asset in dx_assets if asset != "dx-linux-x86_64"}}),
        expect_equal("the lock of rules_dx as root pins no dx binary", rooted.facts, {}),
        expect_equal("rules_dx as root drops every release pin", release_pins(_plan([_mod("rules_dx", True)]), _EVERY_PIN), {}),
    ] + _source_mode_checks(consumer, DEV_SOURCE_FALLBACK["kcov"]) + _source_mode_checks(rooted, TOOLS["kcov"].source) + _prebuilt_file_checks()

def _prebuilt_error(prebuilt):
    return read_prebuilt(prebuilt).error

def _prebuilt_file_checks():
    good = {"release": "topiary-1a2b", "sha256": {"linux_x86_64": _HASH}}
    archive = {"key": "k", "release": "llvm_runtimes-1a2b", "sha256": {"macos_aarch64": _HASH}}
    return [
        expect_equal("a prebuilt.json entry pins its tool", read_prebuilt({"topiary": good}).pins, {"topiary": {"linux_x86_64": _HASH}}),
        expect_equal("a prebuilt.json entry names its release", read_prebuilt({"topiary": good}).releases, {"topiary": "topiary-1a2b"}),
        expect_contains("prebuilt.json pins only prebuilt tools", _prebuilt_error({"dx": good}), "prebuilt.json: dx: not a prebuilt tool"),
        expect_contains("prebuilt.json names a release", _prebuilt_error({"topiary": {"sha256": good["sha256"]}}), "topiary: takes a release name"),
        expect_contains("prebuilt.json pins at least one platform", _prebuilt_error({"topiary": {"release": "r", "sha256": {}}}), "topiary: takes a release name"),
        expect_contains("prebuilt.json keys are the tool's platforms", _prebuilt_error({"kcov": {"release": "r", "sha256": {"macos_arm64": _HASH}}}), "kcov: platform keys are among"),
        expect_contains("prebuilt.json holds sha256 digests", _prebuilt_error({"topiary": {"release": "r", "sha256": {"linux_x86_64": "abc"}}}), "topiary: each sha256 is 64 lowercase hex digits"),
        expect_equal("an archive entry is checked but pins no hub tool", read_prebuilt({"llvm_runtimes": archive, "topiary": good}).pins, {"topiary": {"linux_x86_64": _HASH}}),
        expect_equal("an archive entry names no hub release", read_prebuilt({"llvm_runtimes": archive}).releases, {}),
        expect_contains("an archive entry names its key", _prebuilt_error({"llvm_runtimes": {"release": "r", "sha256": archive["sha256"]}}), "llvm_runtimes: takes a key, a release name"),
        expect_contains("an archive entry keys are its platforms", _prebuilt_error({"llvm_runtimes": archive | {"sha256": {"linux_x86_64": _HASH}}}), "llvm_runtimes: platform keys are among"),
    ]

def _source_mode_checks(hub, kcov):
    """Source mode: every alias of a fully pinned hub reaches its source, kcov the given label, and every platform setting needs prebuilt tools."""
    targets = build_targets(hub.files["BUILD.bazel"])
    dx_targets = build_targets(hub.files["dx/BUILD.bazel"])
    sources = {"dx": SOURCE_LABEL} | SOURCE_TOOLS | GO_TOOLS | {tool: TOOLS[tool].source for tool in NATIVE_TOOLS if tool not in DEV_SOURCE_FALLBACK}
    sources = sources | {tool: TOOLS[tool].source for tool in JAR_TOOLS} | {tool + "_deploy.jar": "@rules_dx" + deploy_jar(tool) for tool in JAR_TOOLS}
    sources = sources | {"python_tool_" + name: tool.source for name, tool in PYTHON_BUNDLE_TOOLS.items()}
    settings = [call for call in targets.values() if call.kind == "config_setting"]
    return [
        expect_equal("source mode routes every hub tool to its source", [name for name, label in sorted(sources.items()) if _source_mode(_actual(targets, name)) != label], []),
        expect_equal("source mode routes every dx subcommand to its own binary", [name for name, label in sorted((DX_SUBCOMMANDS | DX_ARGV0_TOOLS).items()) if _source_mode(_actual(dx_targets, name)) != label], []),
        expect_equal("source mode builds kcov from source, or a consumer from its fallback", _source_mode(_actual(targets, "kcov")), kcov),
        expect_true("a consumer hub has platform settings", len(settings) > 0),
        expect_equal("every platform setting matches only with prebuilt tools", [call.kwargs["name"] for call in settings if call.kwargs.get("flag_values") != {PREBUILT_FLAG: "true"}], []),
    ]

def _source_mode(actual):
    """Returns the label an alias reaches when no platform setting matches: its source-mode branch, else its default."""
    if type(actual) != "dict":
        return actual
    return actual.get(FROM_SOURCE, actual["//conditions:default"])

dx_prebuilt_hub_tests = load_tests(_checks, _hub_checks, _python_checks, _launcher_checks)
