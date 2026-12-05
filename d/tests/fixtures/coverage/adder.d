module adder;

/// Adds two numbers.
int add(int a, int b) pure @safe
{
    return a + b;
}

/// Returns the input unchanged.
int unused(int a) pure @safe
{
    return a;
}
