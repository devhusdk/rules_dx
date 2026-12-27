"""The parts of the @androidsdk build file that need no pins, so an edit to the pins re-fetches no SDK."""

visibility(["//android/private/sdk", "//android/tests"])

def newest_build_tools(versions, minimum):
    """Returns the newest release of versions that is minimum or newer, or an empty string."""
    parsed = [
        ([int(part) for part in version.split(".")], version)
        for version in versions
        if all([part.isdigit() for part in version.split(".")])
    ]
    floor = [int(part) for part in minimum.split(".")]
    return max([([0], "")] + [entry for entry in parsed if entry[0] >= floor])[1]

def app_sdk_substitutions(level, build_tools):
    """Returns the template keys rules_android's SDK BUILD template takes."""
    level = str(level)
    return {
        "__api_levels__": '"' + level + '"',
        "__build_tools_directory__": build_tools,
        "__build_tools_version__": build_tools,
        "__default_api_level__": level,
        "__system_image_dirs__": "",
    }
