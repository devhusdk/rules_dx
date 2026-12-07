module adder_test;

import adder;

@system unittest
{
    assert(add(2, 3) == 5, "two plus three is five");
}
