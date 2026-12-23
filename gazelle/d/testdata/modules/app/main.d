module main;

import greet;
import std.stdio;

enum banner = import("banner.txt");

void main() { writeln(banner, greeting()); }
