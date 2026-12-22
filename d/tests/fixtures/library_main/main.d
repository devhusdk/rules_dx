module main;

import area.util : area;
import std.stdio : writeln;
import text.util : labelled;

void main()
{
    writeln(labelled("area", area(3)));
}
