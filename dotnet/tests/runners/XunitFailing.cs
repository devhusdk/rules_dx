using System;
using System.IO;
using Xunit;

namespace Runners;

public sealed class XunitFailing
{
    [Fact]
    public void FailsWithTheConsoleReplaced()
    {
        Console.SetOut(TextWriter.Null);
        Console.SetError(TextWriter.Null);
        Assert.Fail("the test ran");
    }
}
