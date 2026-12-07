module greet;

/// Builds a greeting for the name.
///
/// Params:
///     name = who to greet
///
/// Returns: the greeting text
string greeting(string name) pure @safe
{
    return "Hello, " ~ name ~ "!";
}

///
@system unittest
{
    assert(greeting("d") == "Hello, d!", "the name is greeted");
}

@system unittest
{
    assert(greeting("") == "Hello, !", "an empty name still greets");
}
