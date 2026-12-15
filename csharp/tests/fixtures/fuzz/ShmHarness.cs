using System;
using System.IO;
using System.Text;
using Fixtures.Fuzz;
using SharpFuzz;

namespace Fixtures.Fuzz;

public static class Harness
{
    public static void Main()
    {
        File.AppendAllText(
            Environment.GetEnvironmentVariable("SHM_ID_LOG")!,
            Environment.GetEnvironmentVariable("__LIBFUZZER_SHM_ID") + "\n"
        );
        Fuzzer.LibFuzzer.Run(span => Parser.Parse(Encoding.UTF8.GetString(span)));
    }
}
