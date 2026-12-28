module dx_fuzz_options;

extern (C) const(char)* __asan_default_options() @nogc nothrow
{
    return "detect_leaks=0";
}
