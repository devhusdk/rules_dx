"""Table rows for the adapter_test.rs cases of the adb install, start and log runners."""

visibility("private")

def adapter_case(name, mode, tool, apk = None, app = None, adb_exit = None):
    """Returns one adapter_test.rs row against the fake_adb binary: its name, data and env."""
    env = {
        "ADAPTER_ADB": "$(rootpath :fake_adb)",
        "ADAPTER_LAUNCHER": "$(rootpath %s)" % tool,
        "ADAPTER_OP": mode,
    }
    if app:
        env["ADAPTER_APP"] = app
    if adb_exit:
        env["ADB_EXIT"] = adb_exit
    return struct(
        name = name,
        data = [tool, ":fake_adb"] + ([apk] if apk else []),
        env = env,
    )
