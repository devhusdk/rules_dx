module adder;

/// Adds two numbers.
///
/// Params:
///     a = the first addend
///     b = the second addend
///
/// Returns: the sum of `a` and `b`
int add(int a, int b) pure @safe
{
    return a + b;
}

///
@system unittest
{
    assert(add(2, 3) == 5, "two plus three is five");
}

/// Returns the input unchanged.
///
/// Params:
///     a = the value to return
///
/// Returns: `a`
int unused(int a) pure @safe
{
    return a;
}

///
@system unittest
{
    assert(unused(7) == 7, "the input is returned unchanged");
}
