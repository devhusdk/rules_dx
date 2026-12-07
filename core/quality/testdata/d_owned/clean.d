module clean;

/// Adds two integers.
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
    assert(add(1, 1) == 2, "one plus one is two");
}

void main()
{
}
