/// The program that ships inside the library.
module app;

import std.stdio : writeln;

shared static this()
{
    writeln("the library's program started");
}

void main()
{
    writeln("the library's main ran");
}
