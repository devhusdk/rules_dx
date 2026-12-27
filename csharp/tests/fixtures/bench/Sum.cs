using System.Linq;
using BenchmarkDotNet.Attributes;

namespace BenchFixture
{
    public class SumBench
    {
        private readonly int[] values = Enumerable.Range(0, 1000).ToArray();

        [Benchmark]
        public int Sum()
        {
            var total = 0;
            foreach (var value in values)
                total += value;
            return total;
        }
    }
}
