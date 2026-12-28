module rules_dx_count_tests;

private bool hasTests()
{
    bool generatedMain;
    foreach (info; ModuleInfo)
    {
        if (info.unitTest !is null)
        {
            return true;
        }
        if (info.name == "__main")
        {
            generatedMain = true;
        }
    }
    return !generatedMain;
}

shared static this()
{
    import core.stdc.stdio : fprintf, stderr;
    import core.stdc.stdlib : exit, getenv;

    if (hasTests())
    {
        return;
    }
    const target = getenv("TEST_TARGET");
    fprintf(stderr, "%s contains no tests. Add one, or remove the target.\n",
            target is null ? "This target".ptr : target);
    exit(1);
}
