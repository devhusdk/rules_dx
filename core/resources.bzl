"""Resource cost declarations for heavy actions and tests."""

visibility(["//android/...", "//api_spec/...", "//apple/...", "//capnproto/...", "//cc/...", "//core/...", "//cuda/...", "//deploy/...", "//dotnet/...", "//erlang/...", "//go/...", "//java/...", "//javascript/...", "//kotlin/...", "//perl/...", "//qt/...", "//rust/...", "//scala/...", "//tools/...", "//typescript/..."])

def dx_bundler_resources(_os_name, _inputs_size):
    """Resource set for JavaScript bundler actions."""
    return {"cpu": 1, "memory": 512}

def dx_tiny_resources(_os_name, _inputs_size):
    """Resource set for actions that run one native single-binary tool measured below 25 MB and 30 ms."""
    return {"cpu": 0.25, "memory": 64}

def dx_light_resources(_os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is a native binary, JVM, .NET or node script measured up to 182 MB in about 3 s."""
    return {"cpu": 0.5, "memory": 208}

def dx_medium_resources(_os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is an interpreter, BEAM VM or Dart or Julia tool, measured up to 623 MB on one core, or a Go check, measured up to 34 MB."""
    return {"cpu": 1, "memory": 512}

def dx_dart_doc_resources(_os_name, inputs_size):
    """Resource set for `dart doc`, measured at 437 MB with 1,063 inputs and up to 1,521 MB with the 1,911 inputs of a Flutter package."""
    return {"cpu": 1, "memory": 512 if inputs_size < 1500 else 1536}

def dx_node_resources(_os_name, _inputs_size):
    """Resource set for a type-aware node or .NET linter, measured below 420 MB and 1.7 cores for a short burst, or a tsc or fsc check or a TypeDoc or .NET API extraction, measured up to 263 MB on about one core."""
    return {"cpu": 1, "memory": 640}

def dx_jvm_lint_resources(_os_name, _inputs_size):
    """Resource set for actions whose heaviest tool is a JVM linter or formatter on serial GC, measured below 480 MB on about one core with -Xmx384m."""
    return {"cpu": 1, "memory": 640}

def dx_analyzer_resources(_os_name, _inputs_size):
    """Resource set for actions that run Dialyzer or JET, measured on one core at up to 640 MB, with one JET run at 1,031 MB."""
    return {"cpu": 1, "memory": 768}

def dx_heavy_resources(_os_name, _inputs_size):
    """Resource set for actions that run a JVM, dotnet, compiler or Xcode tool, measured below 500 MB with the JVM tools capped at -Xmx384m."""
    return {"cpu": 2, "memory": 768}

def dx_check_resources(_os_name, _inputs_size):
    """Resource set for a one-shot stamp check that peaks below 8 MB and runs for milliseconds."""
    return {"cpu": 0, "memory": 16}

def dx_syntax_resources(_os_name, _inputs_size):
    """Resource set for a one-file compiler syntax check or clang-tidy run, which peaks at 359 MB on one core, or a replayed compile check, measured up to 177 MB."""
    return {"cpu": 1, "memory": 450}

def dx_quality_worker_resources(_os_name, _inputs_size):
    """Resource set for a quality plan or parse request."""
    return {"cpu": 0, "memory": 0}

DX_QUALITY_TIERS = ["tiny", "light", "medium", "node", "jvm_lint", "analyzer", "heavy"]

_DX_QUALITY_TIER_RESOURCES = {
    "analyzer": dx_analyzer_resources,
    "heavy": dx_heavy_resources,
    "jvm_lint": dx_jvm_lint_resources,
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

_HEAVY_TEST_CPU = {
    "large": 2,
    "enormous": 4,
}

_RESOURCE_PREFIX = "resources:"

def _resource(reservation):
    """Returns the resource that resources:<name>:<amount> reserves."""
    return reservation.removeprefix(_RESOURCE_PREFIX).rpartition(":")[0]

def _is_cpu_tag(tag):
    """Reports whether tag reserves CPUs."""
    return tag.startswith("cpu:") or tag.startswith("resources:cpu:")

def dx_without_cpu_tags(tags):
    """Returns tags minus cpu:N and resources:cpu:N, which Bazel would copy onto every action of the target."""
    return [tag for tag in (tags or []) if not _is_cpu_tag(tag)]

def dx_without_resource_tags(tags):
    """Returns tags minus every reservation: cpu:N and resources:<name>:<amount>."""
    return [tag for tag in dx_without_cpu_tags(tags) if not tag.startswith(_RESOURCE_PREFIX)]

def _cpu_count(tag):
    """Returns the CPUs a cpu tag asks for, a fraction rounded up to a whole CPU."""
    whole, _, fraction = tag.rpartition(":")[2].partition(".")
    if not (whole + fraction).isdigit():
        fail("tag '%s' must end in a number of CPUs, such as cpu:2" % tag)
    return int(whole or "0") + (1 if fraction.strip("0") else 0)

def _test_cpu(size, tags):
    """Returns the CPUs a test action reserves: its cpu:N or resources:cpu:N tag, else the large or enormous default, else 0."""
    for tag in tags or []:
        if _is_cpu_tag(tag):
            return _cpu_count(tag)
    return _HEAVY_TEST_CPU.get(size, 0)

def dx_test_resources(size, tags):
    """Returns the resources:<name>:<amount> reservations of a test action: whole CPUs from its tags or size, then its other resource tags."""
    cpu = _test_cpu(size, tags)
    return (["resources:cpu:%d" % cpu] if cpu else []) + [tag for tag in dx_without_cpu_tags(tags) if tag.startswith(_RESOURCE_PREFIX)]

def dx_test_requirements(resources, requirements = {}):
    """Returns requirements plus the reservations in resources, which replace those that requirements make of the same resource, because Bazel rejects two amounts."""
    reserved = [_resource(reservation) for reservation in resources]
    kept = {key: value for key, value in requirements.items() if not key.startswith(_RESOURCE_PREFIX) or _resource(key) not in reserved}
    return kept | {reservation: "" for reservation in resources}

def dx_test_execution_info(resources, requirements = {}):
    """Returns the testing.ExecutionInfo that adds requirements and the reservations in resources to the test action alone, or no provider when it would be empty."""
    merged = dx_test_requirements(resources, requirements)
    return [testing.ExecutionInfo(merged)] if merged else []
