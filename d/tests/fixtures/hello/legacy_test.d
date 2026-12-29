module legacy_test;

import legacy;

@safe unittest
{
    assert(doubled(2) == 4, "doubled returns twice the value");
}
