"""Reads the quality requests that plan and runner actions carry in their own arguments, which name paths as path mapping does."""

visibility(["//core/quality/...", "//powershell/tests/..."])

def config_free(path):
    """Returns path with the bazel-out configuration segment path mapping rewrites replaced by cfg."""
    parts = path.split("/", 2)
    return "/".join([parts[0], "cfg", parts[2]]) if parts[0] == "bazel-out" and len(parts) == 3 else path

def _request(text, lists):
    return struct(doc = json.decode(text), lists = lists)

def action_requests(action):
    """The requests in one action's arguments, one per --output group, as its decoded doc and its lists of lines by name."""
    requests = []
    text = None
    lists = {}
    current = None
    for arg in action.argv:
        if arg == "--output":
            if text != None:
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
    if text != None:
        requests.append(_request(text, lists))
    return requests

def quality_requests(actions):
    """The requests the plan and standalone runner actions among actions carry; exec actions carry none, and a parse repeats its plan's."""
    return [
        request
        for action in actions
        if action.mnemonic == "DxQualityPlan" or action.mnemonic.startswith("DxRealQuality")
        for request in action_requests(action)
    ]
