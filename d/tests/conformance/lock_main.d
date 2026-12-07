/// Prints a greeting once the locked semver package compares two versions.
module lock_main;

import semver : SemVer;
import std.exception : enforce;
import std.stdio : writeln;

void main()
{
    enforce(SemVer("1.2.3") < SemVer("1.10.0"), "semver ordering is broken");
    writeln("hello lock");
}
