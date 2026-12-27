using System;
using System.IO;
using System.Threading;
using Xunit.Runners;

namespace RulesDx
{
    internal static class XunitV2Main
    {
        private static int Main()
        {
            int failed = 0;
            TextWriter output = Console.Out;
            TextWriter errors = Console.Error;
            using (ManualResetEventSlim done = new ManualResetEventSlim())
            using (
                AssemblyRunner runner = AssemblyRunner.WithoutAppDomain(
                    typeof(XunitV2Main).Assembly.Location
                )
            )
            {
                runner.OnTestFailed = test =>
                    errors.WriteLine(
                        "{0}: {1}\n{2}",
                        test.TestDisplayName,
                        test.ExceptionMessage,
                        test.ExceptionStackTrace
                    );
                runner.OnErrorMessage = error =>
                {
                    _ = Interlocked.Increment(ref failed);
                    errors.WriteLine(
                        "{0}: {1}\n{2}",
                        error.MesssageType,
                        error.ExceptionMessage,
                        error.ExceptionStackTrace
                    );
                };
                runner.OnExecutionComplete = result =>
                {
                    _ = Interlocked.Add(ref failed, result.TestsFailed);
                    output.WriteLine(
                        "{0} tests, {1} failed, {2} skipped",
                        result.TotalTests,
                        result.TestsFailed,
                        result.TestsSkipped
                    );
                    done.Set();
                };
                runner.Start();
                done.Wait();
                _ = SpinWait.SpinUntil(() => runner.Status == AssemblyRunnerStatus.Idle, -1);
            }
            return failed == 0 ? 0 : 1;
        }
    }
}
