/// Fuzzes the parser of another library.
module guided_fuzz;

import guided : parse;
import ldc.libfuzzer;

mixin DefineTestOneInput!fuzz_target;

/// Passes the input to the parser.
///
/// Params:
///     data = the fuzz input
///
/// Returns: zero
int fuzz_target(in ubyte[] data)
{
    cast(void) parse(data);
    return 0;
}

///
@system unittest
{
    immutable ubyte[] data = [1, 2];
    assert(fuzz_target(data) == 0, "short inputs never reach the overread");
}
