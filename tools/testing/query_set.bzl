"""Query expressions over label lists."""

visibility(["//core/modules/updaters_test", "//tools/testing/opt_out_tags"])

def query_set(labels):
    """Returns the query expression for the labels, quoted because a package name may hold an operator such as `=`."""
    return "set({})".format(" ".join(['"{}"'.format(label) for label in labels]))
