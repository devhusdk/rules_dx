module rules_dx_count_tests;

import core.runtime : Runtime, runModuleUnitTests, UnitTestResult;

private UnitTestResult runToTheEnd()
{
    import core.stdc.stdio : fclose, fopen, remove;
    import core.stdc.stdlib : getenv;

    const file = getenv("TEST_PREMATURE_EXIT_FILE");
    auto created = file is null ? null : fopen(file, "w");
    if (created !is null)
    {
        fclose(created);
    }
    Runtime.extendedModuleUnitTester = null;
    const result = runModuleUnitTests();
    if (created !is null)
    {
        remove(file);
    }
    return result;
}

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
        if (Runtime.extendedModuleUnitTester is null && Runtime.moduleUnitTester is null)
        {
            Runtime.extendedModuleUnitTester = &runToTheEnd;
        }
        return;
    }
    const target = getenv("TEST_TARGET");
    fprintf(stderr, "%s contains no tests. Add one, or remove the target.\n",
            target is null ? "This target".ptr : target);
    exit(1);
}
