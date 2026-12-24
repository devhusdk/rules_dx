module area;

import imperial.units;
import metric.units;

/// Measures a square.
///
/// Params:
///     feet = the length of a side in feet
///
/// Returns: the area in square metres
double area(double feet) pure @safe
{
    return squared(metres(feet));
}

///
@safe unittest
{
    assert(area(10) > 9.29 && area(10) < 9.30, "ten feet are 3.048 metres");
}
