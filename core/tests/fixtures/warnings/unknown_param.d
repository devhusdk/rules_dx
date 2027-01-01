/// Arithmetic.
module unknown_param;

/**
Twice.

Params:
    nope = not there
*/
int twice(int a) pure nothrow @safe @nogc
{
    return a * 2;
}
