module metric.units;

/// Squares a length.
///
/// Params:
///     side = the length in metres
///
/// Returns: the area in square metres
double squared(double side) pure @safe
{
    return side * side;
}

///
@safe unittest
{
    assert(squared(3) == 9, "three metres squared are nine");
}
