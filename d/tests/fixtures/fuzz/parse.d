import ldc.libfuzzer;

import std.algorithm.searching : startsWith;

mixin DefineTestOneInput!fuzz_target;

/// Reads past the buffer on the input "fuz"; Windows, without AddressSanitizer, asserts instead.
///
/// Params:
///     data = the fuzz input
///
/// Returns: zero
int fuzz_target(in ubyte[] data)
{
    static immutable ubyte[3] marker = [0x66, 0x75, 0x7a];
    version (Windows)
        assert(!data.startsWith(marker[]), "the fuzzer reaches this");
    else
    {
        auto p = cast(ubyte*) data.ptr;
        cast(void)(data.startsWith(marker[]) ? (p[data.length] = 0) : 0);
    }
    return 0;
}

///
@system unittest
{
    immutable ubyte[] data = [1, 2];
    assert(fuzz_target(data) == 0, "short inputs never reach the overread");
}
