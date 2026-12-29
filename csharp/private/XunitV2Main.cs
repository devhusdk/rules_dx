using Xunit.Runners;

namespace RulesDx
{
    internal static class XunitV2Main
    {
        private static int Main(string[] args)
        {
            if (args.Length > 0)
            {
                global::System.Console.Error.WriteLine("xunit_v2 takes no test arguments.");
                return 1;
            }
            string only =
                global::System.Environment.GetEnvironmentVariable("TESTBRIDGE_TEST_ONLY") ?? "";
            int failed = 0;
            global::System.IO.TextWriter output = global::System.Console.Out;
            global::System.IO.TextWriter errors = global::System.Console.Error;
            using (global::System.Threading.ManualResetEventSlim done = new())
            using (
                AssemblyRunner runner = AssemblyRunner.WithoutAppDomain(
                    typeof(XunitV2Main).Assembly.Location
                )
            )
            {
                if (!string.IsNullOrEmpty(only))
                {
                    global::System.Text.RegularExpressions.Regex pattern = new(only);
                    runner.TestCaseFilter = test =>
                        pattern.IsMatch(
                            test.TestMethod.TestClass.Class.Name + "#" + test.TestMethod.Method.Name
                        );
                }
                runner.OnTestFailed = test =>
                    errors.WriteLine(
                        "{0}: {1}\n{2}",
                        test.TestDisplayName,
                        test.ExceptionMessage,
                        test.ExceptionStackTrace
                    );
                runner.OnErrorMessage = error =>
                {
                    _ = global::System.Threading.Interlocked.Increment(ref failed);
                    errors.WriteLine(
                        "{0}: {1}\n{2}",
                        error.ExceptionType,
                        error.ExceptionMessage,
                        error.ExceptionStackTrace
                    );
                };
                runner.OnExecutionComplete = result =>
                {
                    _ = global::System.Threading.Interlocked.Add(ref failed, result.TestsFailed);
                    output.WriteLine(
                        "{0} tests, {1} failed, {2} skipped",
                        result.TotalTests,
                        result.TestsFailed,
                        result.TestsSkipped
                    );
                    done.Set();
                };
                global::System.AppContext.SetSwitch("RulesDx.TestsRunning", true);
                runner.Start();
                done.Wait();
                _ = global::System.Threading.SpinWait.SpinUntil(
                    () => runner.Status == AssemblyRunnerStatus.Idle,
                    -1
                );
                global::System.AppContext.SetSwitch("RulesDx.TestsRunning", false);
            }
            return failed == 0 ? 0 : 1;
        }
    }
}
