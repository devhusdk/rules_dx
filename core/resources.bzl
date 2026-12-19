"""Resource cost declarations for heavy actions and tests."""

visibility(["//android/...", "//api_spec/...", "//apple/...", "//capnproto/...", "//cc/...", "//core/...", "//deploy/...", "//dotnet/...", "//erlang/...", "//go/...", "//java/...", "//javascript/...", "//kotlin/...", "//qt/...", "//rust/...", "//scala/...", "//tools/...", "//typescript/..."])

def dx_bundler_resources(_os_name, _inputs_size):
    """Resource set for JavaScript bundler actions."""
    return {"cpu": 1, "memory": 512}

def dx_tiny_resources(_os_name, _inputs_size):
    """Resource set for actions that run one native single-binary tool measured below 25 MB and 30 ms."""
    return {"cpu": 0.25, "memory": 64}

def dx_light_resources(_os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is a native binary, JVM or node script measured below 166 MB in about 3 s."""
    return {"cpu": 0.5, "memory": 208}

def dx_medium_resources(_os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is an interpreter, BEAM VM or Dart or Julia tool, measured up to 623 MB on one core."""
    return {"cpu": 1, "memory": 512}

def dx_dart_doc_resources(_os_name, inputs_size):
    """Resource set for `dart doc`, measured at 437 MB with 1,063 inputs and up to 1,521 MB with the 1,911 inputs of a Flutter package."""
    return {"cpu": 1, "memory": 512 if inputs_size < 1500 else 1536}

def dx_node_resources(_os_name, _inputs_size):
    """Resource set for a type-aware node linter, measured below 410 MB and 1.7 cores for a short burst."""
    return {"cpu": 1, "memory": 640}

def dx_heavy_resources(_os_name, _inputs_size):
    """Resource set for actions that run a JVM, dotnet, compiler or Xcode tool, measured below 500 MB with the JVM tools capped at -Xmx384m."""
    return {"cpu": 2, "memory": 768}

def dx_check_resources(_os_name, _inputs_size):
    """Resource set for a one-shot stamp check that peaks below 8 MB and runs for milliseconds."""
    return {"cpu": 0, "memory": 16}

def dx_syntax_resources(_os_name, _inputs_size):
    """Resource set for a one-file compiler syntax check or clang-tidy run, which peaks at 359 MB on one core."""
    return {"cpu": 1, "memory": 450}

def dx_quality_worker_resources(_os_name, _inputs_size):
    """Resource set for a quality plan or parse request."""
    return {"cpu": 0, "memory": 0}

DX_QUALITY_TIERS = ["tiny", "light", "medium", "node", "heavy"]

_DX_QUALITY_TIER_RESOURCES = {
    "heavy": dx_heavy_resources,
    "light": dx_light_resources,
    "medium": dx_medium_resources,
    "node": dx_node_resources,
    "tiny": dx_tiny_resources,
}

def dx_quality_resource_set(tiers):
    """Returns the top-level resource_set callback for the highest-ranked tier in tiers."""
    rank = DX_QUALITY_TIERS.index("light") if not tiers else 0
    for tier in tiers:
        if tier not in DX_QUALITY_TIERS:
            fail("dx_quality_resource_set: unknown tier '%s'" % tier)
        rank = max(rank, DX_QUALITY_TIERS.index(tier))
    return _DX_QUALITY_TIER_RESOURCES[DX_QUALITY_TIERS[rank]]

_HEAVY_TEST_RESOURCES = {
    "large": {"cpu": 2, "memory": 2048},
    "enormous": {"cpu": 4, "memory": 4096},
}

def _is_cpu_tag(tag):
    """Reports whether tag reserves CPUs."""
    return tag.startswith("cpu:") or tag.startswith("resources:cpu:")

def dx_without_cpu_tags(tags):
    """Returns tags minus cpu:N and resources:cpu:N, which Bazel would copy onto every action of the target."""
    return [tag for tag in (tags or []) if not _is_cpu_tag(tag)]

def dx_test_resource_tags(size, tags):
    """Returns tags minus cpu reservations, plus the missing memory cost of a large or enormous test."""
    tags = dx_without_cpu_tags(tags)
    defaults = _HEAVY_TEST_RESOURCES.get(size, {})
    declared = {}
    for tag in tags:
        parts = tag.split(":")
        if len(parts) == 3 and parts[0] == "resources":
            declared[parts[1]] = True
    if "memory" in defaults and "memory" not in declared:
        tags.append("resources:memory:%d" % defaults["memory"])
    return tags

def dx_test_cpu(size, tags):
    """Returns the CPUs a test action reserves: its cpu:N or resources:cpu:N tag, else the large or enormous default, else 0."""
    for tag in tags or []:
        if _is_cpu_tag(tag):
            return int(tag.rpartition(":")[2])
    return _HEAVY_TEST_RESOURCES.get(size, {}).get("cpu", 0)

def dx_test_execution_info(cpu):
    """Returns the testing.ExecutionInfo that reserves cpu CPUs for the test action alone, or no provider when cpu is 0."""
    if not cpu:
        return []
    return [testing.ExecutionInfo({"resources:cpu:%d" % cpu: ""})]
