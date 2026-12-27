namespace RulesDx
{
    internal static class NUnitMain
    {
        private static int Main(string[] args)
        {
            string[] all = new string[args.Length + 1];
            all[0] = "--noresult";
            args.CopyTo(all, 1);
            return new NUnitLite.AutoRun(typeof(NUnitMain).Assembly).Execute(all);
        }
    }
}
