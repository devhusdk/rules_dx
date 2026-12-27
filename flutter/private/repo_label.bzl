"""Labels in the repositories of rules_dx's own Flutter extensions, for rules_flutter."""

visibility(["@rules_flutter//flutter", "@rules_flutter//flutter/integration_test", "@rules_flutter//flutter/private", "@rules_flutter//tools/dev_tool"])

def flutter_label(label):
    """Resolves a label as rules_dx does."""
    return Label(label)
