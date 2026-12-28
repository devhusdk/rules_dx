using System;
using Xunit;

namespace ExitTest;

public class ExitingTests
{
    [Fact]
    public void Exits()
    {
        if (Environment.GetEnvironmentVariable("EXIT_EARLY") != null)
        {
            Environment.Exit(0);
        }
    }
}
