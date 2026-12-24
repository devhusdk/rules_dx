module area;

import imperial.units;
import metric.units;

/// Returns the area of a square in square metres.
double area(double feet)
{
    return squared(metres(feet));
}

unittest
{
    assert(area(10) > 9.29 && area(10) < 9.30);
}
