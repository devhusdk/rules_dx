module dx_fuzz_driver;

import std.algorithm.iteration : each, filter;
import std.algorithm.searching : any, startsWith;
import std.array : array;
import std.conv : to;
import std.exception : enforce;
import std.file : exists, isDir, read;
import std.range : generate, iota, take;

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
    enforce(!rest.any!(arg => arg.startsWith("-max_total_time=") || (arg.exists && arg.isDir)),
            "fuzz_driver: this binary links no libFuzzer, so it cannot fuzz a corpus directory "
            ~ "or run for a time. It replays input files and runs -runs=N random inputs.");
    auto runArgs = rest.filter!(arg => arg.startsWith("-runs="));
    immutable long runs = runArgs.empty ? 0 : runArgs.front["-runs=".length .. $].to!long;
    auto files = rest.filter!(arg => arg.length > 0 && arg[0] != '-').array;
    enforce(files.length > 0 || runs > 0, "fuzz_driver: pass -runs=N or input files");
    files.each!feedFile;
    iota(runs).each!feedGenerated;
    return 0;
}
