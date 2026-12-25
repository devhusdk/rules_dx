"""A macro that owns the sources it is given."""

visibility(["//owned"])

def wrapper_test(name, srcs):
    native.filegroup(name = name, srcs = srcs)
