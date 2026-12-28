using System;
using System.IO;
using System.Linq;
using BenchmarkDotNet.Attributes;
using DxBench;
using Xunit;

namespace BenchFixture
{
    [MemoryDiagnoser]
    [ShortRunJob]
    [WarmupCount(2)]
    [IterationCount(3)]
    public class CountedBench
    {
        public static int Calls { get; set; }

        [Params(null, "a")]
        public string? Text { get; set; }

        [Benchmark]
        public int Count() => Calls += Text?.Length ?? 1;
    }

    public class ThrowingBench
    {
        private readonly int[] values = { 1 };

        [Benchmark]
        public int Works() => values[0];

        [Benchmark]
        public int Throws() => values[1];
    }

    [InvocationCount(1)]
    public class PlainBench
    {
        private readonly int step = 1;

        public static int Calls { get; set; }

        [Benchmark]
        public int Count() => Calls += step;
    }

    public class BenchRunnerTests
    {
        private static (int Status, bool Measured) Run(string? measure, string filter)
        {
            var outputs = Directory.CreateTempSubdirectory("bench").FullName;
            Environment.SetEnvironmentVariable("TEST_UNDECLARED_OUTPUTS_DIR", outputs);
            Environment.SetEnvironmentVariable("DX_BENCH", measure);
            var status = BenchRunner.Run(
                typeof(BenchRunnerTests).Assembly,
                new[] { "--filter", filter }
            );
            return (status, File.Exists(Path.Combine(outputs, "dx-bench.json")));
        }

        [Fact]
        public void EachCaseRunsOnceWithoutDxBench()
        {
            CountedBench.Calls = 0;
            Assert.Equal((0, false), Run(null, "*CountedBench*"));
            Assert.Equal(2, CountedBench.Calls);
        }

        [Fact]
        public void ThrowingBenchmarkFailsNextToOneThatWorks()
        {
            var status = 0;
            var error = Record.Exception(() => status = Run(null, "*ThrowingBench*").Status);
            Assert.True(error != null || status != 0);
        }

        [Fact]
        public void FilterWithoutMatchFails()
        {
            Assert.Equal((1, false), Run(null, "*Absent*"));
        }

        [Fact]
        public void DxBenchMeasuresAClassWithAJobAttributeOncePerCase()
        {
            var (status, results) = Measure("*CountedBench*");
            Assert.Equal(0, status);
            var names = results
                .Split("\"name\":\"")
                .Skip(1)
                .Select(part => part.Split('"')[0])
                .ToArray();
            Assert.NotEmpty(names);
            Assert.Equal(names.Distinct(), names);
        }

        private static (int Status, string Results) Measure(string filter)
        {
            var (status, measured) = Run("1", filter);
            var outputs = Environment.GetEnvironmentVariable("TEST_UNDECLARED_OUTPUTS_DIR")!;
            return (
                status,
                measured ? File.ReadAllText(Path.Combine(outputs, "dx-bench.json")) : ""
            );
        }

        [Fact]
        public void DxBenchMeasures()
        {
            PlainBench.Calls = 0;
            Assert.Equal((0, true), Run("1", "*PlainBench*"));
            Assert.True(PlainBench.Calls > 1);
        }
    }
}
