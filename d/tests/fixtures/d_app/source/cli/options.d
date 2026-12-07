/// Reads the command line.
module cli.options;

/// Returns the name to greet: the first argument, or "world".
///
/// Params:
///     args = the command line, program name first
///
/// Returns: the name to greet
string nameFrom(string[] args)
{
    return args.length > 1 ? args[1] : "world";
}

///
@system unittest
{
    assert(nameFrom(["app"]) == "world", "no argument greets the world");
    assert(nameFrom(["app", "d"]) == "d", "the first argument is the name");
}
