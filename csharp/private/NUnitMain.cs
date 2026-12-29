namespace RulesDx
{
    internal static class NUnitMain
    {
        private static int Main(string[] args)
        {
            string only = System.Environment.GetEnvironmentVariable("TESTBRIDGE_TEST_ONLY") ?? "";
            bool filtered = !string.IsNullOrEmpty(only);
            string[] all = new string[args.Length + (filtered ? 2 : 1)];
            all[0] = "--noresult";
            args.CopyTo(all, 1);
            if (filtered)
            {
                string pattern = only.Replace('#', '.')
                    .Replace("\\", "\\\\", System.StringComparison.Ordinal)
                    .Replace("'", "\\'", System.StringComparison.Ordinal);
                all[args.Length + 1] = "--where=test =~ '" + pattern + "'";
            }
            System.AppContext.SetSwitch("RulesDx.TestsRunning", true);
            int status = new NUnitLite.AutoRun(typeof(NUnitMain).Assembly).Execute(all);
            System.AppContext.SetSwitch("RulesDx.TestsRunning", false);
            return status;
        }
    }
}
