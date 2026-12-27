"""Reads the quality requests that plan and report-only parse actions carry in their own arguments, which name paths as path mapping does."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")

visibility(["//core/quality/...", "//powershell/tests/...", "//rust/tests"])

def config_free(path):
    """Returns path with the bazel-out configuration segment path mapping rewrites replaced by cfg."""
    parts = path.split("/", 2)
    return "/".join([parts[0], "cfg", parts[2]]) if parts[0] == "bazel-out" and len(parts) == 3 else path

def _output_groups(action):
    """The arguments of an action by the --output they follow: its path, the --parse-plan path and the text and lists of a request."""
    groups = []
    flag = ""
    for arg in action.argv:
        if arg == "--output":
            groups.append({"lists": {}, "output": "", "parse_plan": "", "text": ""})
        elif flag in ["--output", "--parse-plan"]:
            groups[-1][flag[2:].replace("-", "_")] = config_free(arg)
        elif arg.startswith("--json="):
            groups[-1]["text"] += arg[len("--json="):]
        elif arg.startswith("--list="):
            groups[-1]["lists"][arg[len("--list="):]] = []
        elif arg.startswith("--line="):
            groups[-1]["lists"].values()[-1].append(arg[len("--line="):])
        flag = arg
    return groups

def _requests(groups):
    return [struct(doc = json.decode(group["text"]), lists = group["lists"]) for group in groups if group["text"]]

def action_requests(action):
    """The requests in one action's arguments, one per --output group that has one, as its decoded doc and its lists of lines by name."""
    return _requests(_output_groups(action))

def quality_requests(actions):
    """The requests the plan actions among actions carry, and the parse actions that only read upstream diagnostics; exec actions and the parse of a capture carry none."""
    return [
        request
        for action in actions
        if action.mnemonic in ["DxQualityPlan", "DxQualityParse"]
        for request in action_requests(action)
    ]

def _result_requests(actions, results):
    """Returns the requests behind result files. One plan action holds the requests of several results; the parse plan path ties each to its own."""
    paths = [config_free(result.path) for result in results]
    groups = [group for action in actions if action.mnemonic in ["DxQualityPlan", "DxQualityParse"] for group in _output_groups(action)]
    parsed = [group for group in groups if group["output"] in paths]
    parse_plans = [group["parse_plan"] for group in parsed if group["parse_plan"]]
    return _requests(parsed + [group for group in groups if group["output"] not in paths and group["parse_plan"] in parse_plans])

def check_unsafe_runs(env, target, tool):
    """Checks a lint of the tool has a second run that differs only in unsafe_fixes, and that only dx_results_unsafe reaches it."""
    groups = target[OutputGroupInfo]
    runs = {}
    for name in ["dx_results", "dx_results_unsafe"]:
        requests = _result_requests(target.actions, groups[name].to_list())
        runs[name] = [request.doc for request in requests if tool in request.doc["tools"]]
    safe = runs["dx_results"]
    asserts.true(env, len(safe) > 0, "dx_results has no run of " + tool)
    asserts.equals(env, [], [doc for doc in safe if "unsafe_fixes" in doc], "dx_results reaches an unsafe run")
    asserts.true(env, {json.encode(doc | {"unsafe_fixes": True}): None for doc in safe} == {json.encode(doc): None for doc in runs["dx_results_unsafe"]}, "the unsafe runs of %s are not its safe runs with unsafe_fixes" % tool)
    asserts.equals(env, len(groups.dx_results.to_list()), len(groups.dx_results_unsafe.to_list()), "the groups hold a result of different shards")
