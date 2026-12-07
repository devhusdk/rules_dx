module greet;

/**
 * Returns a greeting for `name`.
 *
 * Params:
 *     name = the person to greet.
 *
 * Returns: the greeting text.
 *
 * Example:
 * ---
 * assert(greet("x") == "hello x");
 * ---
 */
string greet(string name) pure @safe
{
    return "hello " ~ name;
}

///
@safe pure unittest
{
    assert(greet("x") == "hello x", "greeting must prefix the name");
}
