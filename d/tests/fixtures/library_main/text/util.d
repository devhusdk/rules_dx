/// Formats measurements.
module text.util;

import std.conv : to;

/// Returns a labelled number.
///
/// Params:
///     label = the text before the number
///     number = the number
///
/// Returns: the label and the number
string labelled(string label, int number) pure @safe
{
    return label ~ " " ~ number.to!string;
}
