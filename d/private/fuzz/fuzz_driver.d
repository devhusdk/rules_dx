/// Stands in for libFuzzer's `main` when a d_fuzz_test binary is built without the pinned
/// libFuzzer: on Windows, where lld-link cannot take -fsanitize=fuzzer, and when the binary
/// is built outside the fuzz transition. It feeds each input file, then `-runs=N` generated
/// inputs, to the target's LLVMFuzzerTestOneInput.
module dx_fuzz_driver;

import std.algorithm.iteration : each, filter;
import std.algorithm.searching : startsWith;
import std.array : array;
import std.conv : to;
import std.exception : enforce;
import std.file : read;
import std.range : generate, iota, take;

/// The target entry point provided by the fuzz target.
pragma(mangle, "LLVMFuzzerTestOneInput")
private extern (C) int fuzzerTestOneInput(const(ubyte)* data, size_t size);

private void feedFile(string path)
{
    const(ubyte)[] bytes = cast(const(ubyte)[]) read(path);
    cast(void) fuzzerTestOneInput(bytes.ptr, bytes.length);
}

private ubyte nextByte(ref uint state)
{
    state = state * 1_664_525u + 1_013_904_223u;
    return cast(ubyte)(state >> 24);
}

private void feedGenerated(long run)
{
    uint state = cast(uint)(12_345 + run);
    auto input = generate!(() => nextByte(state)).take(cast(size_t)(run % 64)).array;
    cast(void) fuzzerTestOneInput(input.ptr, input.length);
}

int main(string[] args)
{
    const rest = args[1 .. $];
    auto runArgs = rest.filter!(arg => arg.startsWith("-runs="));
    immutable long runs = runArgs.empty ? 0 : runArgs.front["-runs=".length .. $].to!long;
    auto files = rest.filter!(arg => arg.length > 0 && arg[0] != '-').array;
    enforce(files.length > 0 || runs > 0, "fuzz_driver: pass -runs=N or input files");
    files.each!feedFile;
    iota(runs).each!feedGenerated;
    return 0;
}
