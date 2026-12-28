using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using BenchmarkDotNet.Configs;
using BenchmarkDotNet.ConsoleArguments;
using BenchmarkDotNet.Environments;
using BenchmarkDotNet.Exporters.Json;
using BenchmarkDotNet.Jobs;
using BenchmarkDotNet.Loggers;
using BenchmarkDotNet.Running;
using BenchmarkDotNet.Toolchains.InProcess.NoEmit;
using TypeFilter = BenchmarkDotNet.Running.TypeFilter;

namespace DxBench
{
    public static class BenchRunner
    {
        private static readonly string[] AllBenchmarks = { "--filter", "*" };

        public static int Run(Assembly benchmarks, string[] args)
        {
            var outDir =
                Environment.GetEnvironmentVariable("TEST_UNDECLARED_OUTPUTS_DIR")
                ?? Directory.GetCurrentDirectory();
            var artifacts = Path.Combine(outDir, "BenchmarkDotNet.Artifacts");
            var config = DefaultConfig
                .Instance.WithOption(ConfigOptions.DisableOptimizationsValidator, true)
                .WithArtifactsPath(artifacts);
            var switches = args.Length == 0 ? AllBenchmarks : args;
            DetectCpu();
            if (Environment.GetEnvironmentVariable("DX_BENCH") != "1")
                return Execute(benchmarks, switches, config, RunOnce);
            var code = Execute(
                benchmarks,
                switches,
                config
                    .AddJob(Job.ShortRun.WithToolchain(InProcessNoEmitToolchain.Instance))
                    .AddExporter(JsonExporter.Full),
                Measured
            );
            return code != 0
                ? code
                : Convert(
                    Path.Combine(artifacts, "results"),
                    Path.Combine(outDir, "dx-bench.json")
                );
        }

        private static int Execute(
            Assembly benchmarks,
            string[] switches,
            ManualConfig config,
            Func<BenchmarkRunInfo, ManualConfig, BenchmarkRunInfo> remake
        )
        {
            var logger = ConsoleLogger.Default;
            var (parsed, switchConfig, _) = ConfigParser.Parse(switches, logger, config);
            if (!parsed)
                return 1;
            var (_, types) = TypeFilter.GetTypesWithRunnableBenchmarks(
                Array.Empty<Type>(),
                new[] { benchmarks },
                logger
            );
            var runs = TypeFilter
                .Filter(ManualConfig.Union(config, switchConfig), types)
                .Select(run => remake(run, config))
                .ToArray();
            if (runs.Length == 0)
            {
                Console.Error.WriteLine("no benchmark matches " + string.Join(" ", switches));
                return 1;
            }
            return BenchmarkRunner
                .Run(runs)
                .All(summary =>
                    !summary.HasCriticalValidationErrors
                    && summary.Reports.All(report => report.Success)
                )
                ? 0
                : 1;
        }

        // Why: job and diagnoser attributes on a benchmark class win over the config of the run and add
        // iterations, so each case is made again with the one job and without those attributes.
        private static BenchmarkRunInfo RunOnce(BenchmarkRunInfo run, ManualConfig config)
        {
            var once = ImmutableConfigBuilder.Create(config);
            var job = Job.Dry.WithToolchain(InProcessNoEmitToolchain.Instance);
            var cases = run
                .BenchmarksCases.DistinctBy<BenchmarkCase, object>(
                    benchmark => benchmark.Parameters,
                    ReferenceEqualityComparer.Instance
                )
                .Select(benchmark =>
                    BenchmarkCase.Create(benchmark.Descriptor, job, benchmark.Parameters, once)
                )
                .ToArray();
            return new BenchmarkRunInfo(cases, run.Type, once);
        }

        // Why: a job attribute names no toolchain, and the default one builds a project that does not exist
        // here, so every job moves to the in-process toolchain and jobs that become equal run once.
        private static BenchmarkRunInfo Measured(BenchmarkRunInfo run, ManualConfig config)
        {
            var cases = run
                .BenchmarksCases.Select(benchmark =>
                    BenchmarkCase.Create(
                        benchmark.Descriptor,
                        benchmark.Job.WithToolchain(InProcessNoEmitToolchain.Instance),
                        benchmark.Parameters,
                        benchmark.Config
                    )
                )
                .DistinctBy(benchmark =>
                    (
                        benchmark.Descriptor.WorkloadMethod,
                        benchmark.Parameters.DisplayInfo,
                        benchmark.Job.DisplayInfo
                    )
                )
                .ToArray();
            return new BenchmarkRunInfo(cases, run.Type, run.Config);
        }

        // Why: BenchmarkDotNet asks Windows PowerShell for the CPU name, and PowerShell first reads every
        // module on PSModulePath, which takes 20 s on a GitHub runner. The query needs only CimCmdlets.
        private static void DetectCpu()
        {
            if (!OperatingSystem.IsWindows())
                return;
            const string variable = "PSModulePath";
            var modulePath = Environment.GetEnvironmentVariable(variable);
            Environment.SetEnvironmentVariable(
                variable,
                Path.Combine(
                    Environment.SystemDirectory,
                    "WindowsPowerShell",
                    "v1.0",
                    "Modules",
                    "CimCmdlets"
                )
            );
            try
            {
                _ = HostEnvironmentInfo.GetCurrent().Cpu.Value;
            }
            finally
            {
                Environment.SetEnvironmentVariable(variable, modulePath);
            }
        }

        private static int Convert(string resultsDir, string output)
        {
            var rows = new List<Dictionary<string, object>>();
            var reports = Directory.Exists(resultsDir)
                ? Directory.GetFiles(resultsDir, "*-report-full.json")
                : Array.Empty<string>();
            foreach (var report in reports.OrderBy(p => p, StringComparer.Ordinal))
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(report));
                foreach (var bench in doc.RootElement.GetProperty("Benchmarks").EnumerateArray())
                {
                    if (
                        !bench.TryGetProperty("Statistics", out var stats)
                        || stats.ValueKind != JsonValueKind.Object
                    )
                        continue;
                    rows.Add(
                        new Dictionary<string, object>
                        {
                            ["name"] = bench.GetProperty("FullName").GetString() ?? "",
                            ["unit"] = "ns",
                            ["mean"] = stats.GetProperty("Mean").GetDouble(),
                            ["stddev"] = stats.GetProperty("StandardDeviation").GetDouble(),
                            ["iterations"] = stats.GetProperty("N").GetInt32(),
                        }
                    );
                }
            }
            if (rows.Count == 0)
            {
                Console.Error.WriteLine("BenchmarkDotNet wrote no results under " + resultsDir);
                return 1;
            }
            File.WriteAllText(
                output,
                JsonSerializer.Serialize(
                    new Dictionary<string, object>
                    {
                        ["schema"] = "dx-bench/v1",
                        ["results"] = rows,
                    }
                )
            );
            return 0;
        }
    }
}
