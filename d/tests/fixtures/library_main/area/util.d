/// Measures shapes.
module area.util;

/// Returns the area of a square.
///
/// Params:
///     side = the length of one side
///
/// Returns: the area
int area(int side) pure @safe
{
    import shapes.square : squared;

    return squared(side);
}
