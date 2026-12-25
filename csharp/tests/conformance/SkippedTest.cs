using System;
using System.Threading.Tasks;
using Xunit;
using Xunit.Runner.InProc.SystemConsole;

namespace Conformance;

public class SkippedTests
{
    [Fact(Skip = "registered, but skipped at runtime")]
    public void IsSkipped() => throw new InvalidOperationException("a skipped test ran");
}

internal static class Program
{
    private static Task<int> Main(string[] args) => ConsoleRunner.Run(args);
}
