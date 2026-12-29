/// Crashes on input that starts with "dxdl", which only guided fuzzing reaches.
module guided;

/// Reads past the buffer on the input "dxdl". Windows, without AddressSanitizer, asserts instead.
///
/// Params:
///     data = the input
///
/// Returns: how many bytes match
size_t parse(in ubyte[] data) @system
{
    static immutable ubyte[4] marker = [0x64, 0x78, 0x64, 0x6c];
    foreach (index, want; marker)
    {
        if (index >= data.length || data[index] != want)
        {
            return index;
        }
    }
    version (Windows)
        assert(0, "guided fuzzing reaches this");
    else
        return data.ptr[data.length];
}

///
@system unittest
{
    immutable ubyte[] data = [0x64, 0x78];
    assert(parse(data) == 2, "short inputs never reach the overread");
}
