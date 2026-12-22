namespace DxBench
{
    internal static class BenchMain
    {
        public static int Main(string[] args) => BenchRunner.Run(typeof(BenchMain).Assembly, args);
    }
}
