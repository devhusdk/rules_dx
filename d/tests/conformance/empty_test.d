module empty_test;

import greet : greet;

string greeting() pure @safe
{
    return greet("world");
}
