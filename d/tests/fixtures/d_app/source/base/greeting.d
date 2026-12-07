/// Builds the greeting the app prints.
module base.greeting;

/// Returns the greeting for `name`.
///
/// Params:
///     name = who to greet
///
/// Returns: the greeting text
string greeting(string name)
{
    return "Hello, " ~ name ~ "!";
}

///
@system unittest
{
    assert(greeting("d") == "Hello, d!", "the name is greeted");
}
