"""Reads the quality requests that plan and report-only parse actions carry in their own arguments, which name paths as path mapping does."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")

visibility(["//core/quality/...", "//powershell/tests/...", "//rust/tests"])

def config_free(path):
    """Returns path with the bazel-out configuration segment path mapping rewrites replaced by cfg."""
    parts = path.split("/", 2)
    return "/".join([parts[0], "cfg", parts[2]]) if parts[0] == "bazel-out" and len(parts) == 3 else path

def _request(text, lists):
    return struct(doc = json.decode(text), lists = lists)

def action_requests(action):
    """The requests in one action's arguments, one per --output group that has one, as its decoded doc and its lists of lines by name."""
    requests = []
    text = ""
    lists = {}
    current = None
    for arg in action.argv:
        if arg == "--output":
            if text:
                requests.append(_request(text, lists))
            text = ""
            lists = {}
        elif arg.startswith("--json="):
            text += arg[len("--json="):]
        elif arg.startswith("--list="):
            current = arg[len("--list="):]
            lists[current] = []
        elif arg.startswith("--line="):
            lists[current].append(arg[len("--line="):])
    if text:
        requests.append(_request(text, lists))
    return requests

def quality_requests(actions):
    """The requests the plan actions among actions carry, and the parse actions that only read upstream diagnostics; exec actions and the parse of a capture carry none."""
    return [
        request
        for action in actions
        if action.mnemonic in ["DxQualityPlan", "DxQualityParse"]
        for request in action_requests(action)
    ]

def _producers(actions, files):
    """Returns the actions that produce files, with every action they depend on; a quality result is a plan, an exec and a parse away from its inputs."""
    producers = {f: action for action in actions for f in action.outputs.to_list()}
    found = {}
    for _ in range(4):
        reached = {f: producers[f] for f in files if f in producers and f not in found}
        found.update(reached)
        files = [f for action in reached.values() for f in action.inputs.to_list()]
    return found.values()

def check_unsafe_runs(env, target, tool):
    """Checks a lint of the tool has a second run that differs only in unsafe_fixes, and that only dx_results_unsafe reaches it."""
    groups = target[OutputGroupInfo]
    runs = {}
    for name in ["dx_results", "dx_results_unsafe"]:
        requests = quality_requests(_producers(target.actions, groups[name].to_list()))
        runs[name] = [request.doc for request in requests if tool in request.doc["tools"]]
    safe = runs["dx_results"]
    asserts.true(env, len(safe) > 0, "dx_results has no run of " + tool)
    asserts.equals(env, [], [doc for doc in safe if "unsafe_fixes" in doc], "dx_results reaches an unsafe run")
    asserts.true(env, {json.encode(doc | {"unsafe_fixes": True}): None for doc in safe} == {json.encode(doc): None for doc in runs["dx_results_unsafe"]}, "the unsafe runs of %s are not its safe runs with unsafe_fixes" % tool)
    asserts.equals(env, len(groups.dx_results.to_list()), len(groups.dx_results_unsafe.to_list()), "the groups hold a result of different shards")
