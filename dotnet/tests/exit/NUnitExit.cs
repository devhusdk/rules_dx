using System;
using NUnit.Framework;

namespace ExitTest;

public class ExitingTests
{
    [Test]
    public void Exits()
    {
        if (Environment.GetEnvironmentVariable("EXIT_EARLY") != null)
        {
            Environment.Exit(0);
        }
    }
}
