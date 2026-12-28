module dx_fuzz_options;

private extern (C) const(char)* __asan_default_options() @nogc nothrow
{
    return "detect_leaks=0";
}
