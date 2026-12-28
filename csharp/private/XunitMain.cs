namespace RulesDx
{
    internal static class XunitMain
    {
        private static int Main(string[] args)
        {
            System.AppContext.SetSwitch("RulesDx.TestsRunning", true);
            int status = global::Xunit
                .Runner.InProc.SystemConsole.ConsoleRunner.Run(args)
                .GetAwaiter()
                .GetResult();
            System.AppContext.SetSwitch("RulesDx.TestsRunning", false);
            return status;
        }
    }
}
