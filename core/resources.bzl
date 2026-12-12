"""Resource cost declarations for heavy actions and tests."""

visibility(["//android/...", "//api_spec/...", "//apple/...", "//cc/...", "//core/...", "//dotnet/...", "//erlang/...", "//go/...", "//java/...", "//javascript/...", "//kotlin/...", "//rust/...", "//scala/...", "//tools/...", "//typescript/..."])

_EXTRA_MEMORY_MB = 512

def _memory(os_name, linux_mb):
    """Returns the memory estimate for one host OS."""
    if os_name.startswith("win") or os_name in ("osx", "macos", "darwin"):
        return linux_mb + _EXTRA_MEMORY_MB
    return linux_mb

def dx_bundler_resources(os_name, _inputs_size):
    """Resource set for JavaScript bundler actions."""
    return {"cpu": 1, "memory": _memory(os_name, 1536)}

def dx_light_resources(os_name, _inputs_size):
    """Resource set for actions that run only native single-binary tools."""
    return {"cpu": 1, "memory": _memory(os_name, 512)}

def dx_medium_resources(os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is an interpreter or BEAM VM, measured below 150 MB on one core."""
    return {"cpu": 1, "memory": _memory(os_name, 512)}

def dx_heavy_resources(os_name, _inputs_size):
    """Resource set for actions that run a JVM, dotnet, node, compiler or Xcode tool, measured below 500 MB with the JVM tools capped at -Xmx384m."""
    return {"cpu": 2, "memory": _memory(os_name, 768)}

def dx_syntax_resources(os_name, _inputs_size):
    """Resource set for a one-file compiler syntax check or clang-tidy run, which peaks near 300 MB on one core."""
    return {"cpu": 1, "memory": _memory(os_name, 512)}

def dx_quality_worker_resources(_os_name, _inputs_size):
    """Resource set for a quality plan or parse request in a persistent worker."""
    return {"cpu": 0.25, "memory": 64}

DX_QUALITY_TIERS = ["light", "medium", "heavy"]

_DX_QUALITY_TIER_RESOURCES = {
    "heavy": dx_heavy_resources,
    "light": dx_light_resources,
    "medium": dx_medium_resources,
}

def dx_quality_resource_set(tiers):
    """Returns the top-level resource_set callback for the highest-ranked tier in tiers."""
    rank = 0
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
