using NUnitLite;

namespace EmptyTest;

internal static class Program
{
    private static int Main(string[] args) =>
        new AutoRun(typeof(SkippedTests).Assembly).Execute(args);
}
