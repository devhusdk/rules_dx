module units_test;

import imperial.units;

@safe unittest
{
    assert(metres(0) == 0, "no feet are no metres");
}
