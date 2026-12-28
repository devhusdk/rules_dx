module exit_d_test;

@system unittest
{
    import core.stdc.stdlib : exit, getenv;

    if (getenv("EXIT_EARLY") !is null)
    {
        exit(0);
    }
}
