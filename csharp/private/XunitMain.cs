namespace RulesDx
{
    internal static class XunitMain
    {
        private static int Main(string[] args)
        {
            return global::Xunit
                .Runner.InProc.SystemConsole.ConsoleRunner.Run(args)
                .GetAwaiter()
                .GetResult();
        }
    }
}
