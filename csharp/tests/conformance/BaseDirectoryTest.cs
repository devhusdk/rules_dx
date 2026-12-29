using System;
using System.IO;

internal static class BaseDirectoryTest
{
    private static int Main()
    {
        string runfiles = Path.GetFullPath(Environment.GetEnvironmentVariable("TEST_SRCDIR")!);
        bool declared = Path.GetFullPath(AppContext.BaseDirectory)
            .StartsWith(runfiles, StringComparison.Ordinal);
        bool content = File.Exists(Path.Combine(AppContext.BaseDirectory, "data.txt"));
        Console.WriteLine($"{AppContext.BaseDirectory} declared={declared} content={content}");
        return declared && content ? 0 : 1;
    }
}
