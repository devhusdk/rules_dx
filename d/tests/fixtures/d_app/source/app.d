/// The d-app command line program.
module app;

import base.banner : banner;
import base.greeting : greeting;
import cli.options : nameFrom;
import semver : SemVer;
import std.stdio : write, writeln;

void main(string[] args)
{
    write(banner);
    writeln(greeting(nameFrom(args)));
    writeln("semver ", SemVer("1.2.3") < SemVer("1.10.0") ? "orders" : "is broken");
}
