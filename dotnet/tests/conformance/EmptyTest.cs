using System.Threading.Tasks;
using Xunit.Runner.InProc.SystemConsole;

namespace Conformance;

internal static class Program
{
    private static Task<int> Main(string[] args) => ConsoleRunner.Run(args);
}
