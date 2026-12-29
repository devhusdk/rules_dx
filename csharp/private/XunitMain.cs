namespace RulesDx
{
    internal static class XunitMain
    {
        private static readonly System.Buffers.SearchValues<char> Metacharacters =
            System.Buffers.SearchValues.Create("\\()[]{}*+?^$");

        private static int Main(string[] args)
        {
            string only = System.Environment.GetEnvironmentVariable("TESTBRIDGE_TEST_ONLY") ?? "";
            if (!TrySelect(only, out string[] selected))
            {
                System.Console.Error.WriteLine(
                    "xunit selects by name: --test_filter takes Class#method names, ^, $ and |."
                );
                return 1;
            }
            string[] all = new string[args.Length + selected.Length];
            args.CopyTo(all, 0);
            selected.CopyTo(all, args.Length);
            System.AppContext.SetSwitch("RulesDx.TestsRunning", true);
            int status = global::Xunit
                .Runner.InProc.SystemConsole.ConsoleRunner.Run(all)
                .GetAwaiter()
                .GetResult();
            System.AppContext.SetSwitch("RulesDx.TestsRunning", false);
            return status;
        }

        private static bool TrySelect(string only, out string[] selected)
        {
            string[] names = only.Length == 0 ? System.Array.Empty<string>() : only.Split('|');
            selected = new string[names.Length * 2];
            for (int i = 0; i < names.Length; i++)
            {
                bool first = names[i].StartsWith('^', System.StringComparison.Ordinal);
                bool last = names[i].EndsWith('$', System.StringComparison.Ordinal);
                string name = names[i]
                    .Substring(first ? 1 : 0, names[i].Length - (first ? 1 : 0) - (last ? 1 : 0))
                    .Replace("\\.", ".", System.StringComparison.Ordinal)
                    .Replace('#', '.');
                if (
                    System.MemoryExtensions.ContainsAny(
                        System.MemoryExtensions.AsSpan(name),
                        Metacharacters
                    )
                )
                {
                    return false;
                }
                selected[2 * i] = "-method";
                selected[(2 * i) + 1] = (first ? "" : "*") + name + (last ? "" : "*");
            }
            return true;
        }
    }
}
