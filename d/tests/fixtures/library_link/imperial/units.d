module imperial.units;

/// Converts a length.
///
/// Params:
///     feet = the length in feet
///
/// Returns: the length in metres
double metres(double feet) pure @safe
{
    return feet * 0.3048;
}

///
@safe unittest
{
    assert(metres(1) == 0.3048, "a foot is 0.3048 metres");
}
