using System;
using System.Reflection;
using System.Threading;
using Xunit.Runners;

namespace EmptyTest;

internal static class Program
{
    private static int Main(string[] args)
    {
        int failed = 0;
        using ManualResetEventSlim done = new();
        using AssemblyRunner runner = AssemblyRunner.WithoutAppDomain(
            Assembly.GetExecutingAssembly().Location
        );
        runner.TestCaseFilter = test =>
            args.Length == 0 || test.DisplayName.Contains(args[0], StringComparison.Ordinal);
        runner.OnTestFailed = test =>
            Console.Error.WriteLine($"{test.TestDisplayName}: {test.ExceptionMessage}");
        runner.OnExecutionComplete = result =>
        {
            failed = result.TestsFailed;
            done.Set();
        };
        runner.Start();
        done.Wait();
        SpinWait.SpinUntil(() => runner.Status == AssemblyRunnerStatus.Idle);
        return failed;
    }
}
