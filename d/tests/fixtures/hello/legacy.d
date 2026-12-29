module legacy;

/// Doubles a value the old way.
///
/// Params:
///     value = the number to double
///
/// Returns: twice the value
deprecated("use doubled") int twice(int value) @safe pure
{
    return value * 2;
}

/// Doubles a value.
///
/// Params:
///     value = the number to double
///
/// Returns: twice the value
int doubled()(int value)
{
    return twice(value);
}

///
@safe unittest
{
    assert(doubled(0) == 0, "zero stays zero");
}
