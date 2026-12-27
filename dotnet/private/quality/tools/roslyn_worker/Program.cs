using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Dx.Quality.Roslyn;

internal static class Program
{
    private const string DeclaredReferences = "_ReferenceTrimmer_DeclaredReferences.tsv";
    private const string UnusedReference = "warning RT0001: ";
    private const string Usage =
        "usage: roslyn_worker CSC_DLL @params... | CSC_DLL --persistent_worker";

    private static int Main(string[] args)
    {
        if (args.Length < 2)
        {
            Console.Error.WriteLine(Usage);
            return 2;
        }
        Compiler csc;
        try
        {
            csc = new Compiler(Path.GetFullPath(args[0]));
        }
        catch (Exception err)
            when (err
                    is IOException
                        or BadImageFormatException
                        or InvalidOperationException
                        or MissingMemberException
            )
        {
            Console.Error.WriteLine($"roslyn_worker: {args[0]}: {err.Message}");
            return 1;
        }
        if (args[1] == "--persistent_worker")
        {
            using var protocol = Console.OpenStandardOutput();
            return Serve(Console.In, protocol, csc);
        }
        var files = args[1..];
        if (!files.All(file => file.StartsWith('@', StringComparison.Ordinal)))
        {
            Console.Error.WriteLine(Usage);
            return 2;
        }
        var lines = new List<string>();
        try
        {
            foreach (var file in files)
            {
                lines.AddRange(File.ReadAllLines(file[1..]));
            }
        }
        catch (Exception err) when (err is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine($"roslyn_worker: {string.Join(" ", files)}: {err.Message}");
            return 1;
        }
        var (exitCode, output) = Handle(lines, new Dictionary<string, string>(), csc);
        Console.Out.Write(output);
        return exitCode;
    }

    private static int Serve(TextReader input, Stream protocol, Compiler csc)
    {
        string? line;
        while ((line = input.ReadLine()) != null)
        {
            if (line.Length == 0)
            {
                continue;
            }
            var request = JsonElement.Parse(line);
            var lines = new List<string>();
            if (request.TryGetProperty("arguments", out var arguments))
            {
                foreach (var argument in arguments.EnumerateArray())
                {
                    lines.Add(argument.GetString() ?? "");
                }
            }
            var digests = new Dictionary<string, string>();
            if (request.TryGetProperty("inputs", out var inputs))
            {
                foreach (var file in inputs.EnumerateArray())
                {
                    if (
                        file.TryGetProperty("path", out var path)
                        && file.TryGetProperty("digest", out var digest)
                    )
                    {
                        digests[path.GetString() ?? ""] = digest.GetString() ?? "";
                    }
                }
            }
            var id = request.TryGetProperty("requestId", out var requestId)
                ? requestId.GetInt32()
                : 0;
            var (exitCode, output) = Handle(lines, digests, csc);
            using (var writer = new Utf8JsonWriter(protocol))
            {
                writer.WriteStartObject();
                writer.WriteNumber("exitCode", exitCode);
                writer.WriteString("output", output);
                writer.WriteNumber("requestId", id);
                writer.WriteEndObject();
            }
            protocol.WriteByte((byte)'\n');
            protocol.Flush();
        }
        return 0;
    }

    private static (int ExitCode, string Output) Handle(
        List<string> lines,
        IReadOnlyDictionary<string, string> digests,
        Compiler csc
    )
    {
        if (lines.Count > 0 && lines[0] == "--runtime_packages")
        {
            return RuntimePackages.Handle(lines);
        }
        var cscArgs = new List<string>(lines);
        var status = TakeOption(cscArgs, "--status");
        if (status == null)
        {
            return (1, "roslyn_worker: request has no --status PATH\n");
        }
        cscArgs.Remove("/utf8output");
        var cwd = Directory.GetCurrentDirectory();
        cscArgs.Add($"/pathmap:{cwd}=.");

        using var captured = new StringWriter();
        var assembly = FlagValue(cscArgs, "/out:");
        if (assembly != null)
        {
            try
            {
                var directory = Path.GetDirectoryName(Path.GetFullPath(assembly))!;
                Directory.CreateDirectory(directory);
                File.Delete(assembly);
                UseAbsoluteDeclaredReferences(cscArgs, directory);
            }
            catch (Exception err) when (err is IOException or UnauthorizedAccessException)
            {
                return (1, $"roslyn_worker: {assembly}: {err.Message}\n");
            }
        }
        var stdout = Console.Out;
        var stderr = Console.Error;
        int code;
        Console.SetOut(captured);
        Console.SetError(captured);
        try
        {
            code = csc.Run(cscArgs, cwd, captured, digests);
        }
        catch (TargetInvocationException err)
        {
            captured.WriteLine($"roslyn_worker: csc crashed: {err.InnerException}");
            code = 1;
        }
        finally
        {
            Console.SetOut(stdout);
            Console.SetError(stderr);
        }
        try
        {
            var log = FlagValue(cscArgs, "/errorlog:")?.Split(',')[0];
            if (log != null && File.Exists(log))
            {
                File.WriteAllText(log, Sarif.Normalize(File.ReadAllText(log), cwd));
            }
            if (assembly != null && !File.Exists(assembly))
            {
                File.WriteAllBytes(assembly, []);
            }
        }
        catch (Exception err)
            when (err is IOException or UnauthorizedAccessException or JsonException)
        {
            captured.WriteLine($"roslyn_worker: normalizing the error log: {err.Message}");
            return (1, captured.ToString());
        }
        try
        {
            File.WriteAllText(status, $"{code}\n");
        }
        catch (Exception err) when (err is IOException or UnauthorizedAccessException)
        {
            captured.WriteLine($"roslyn_worker: {status}: {err.Message}");
            return (1, captured.ToString());
        }
        return (0, WithoutUnusedReferences(captured.ToString()));
    }

    private static string WithoutUnusedReferences(string output) =>
        string.Concat(
            output
                .Split('\n')
                .Where(line => !line.StartsWith(UnusedReference, StringComparison.Ordinal))
                .Select((line, index) => index == 0 ? line : $"\n{line}")
        );

    private static void UseAbsoluteDeclaredReferences(List<string> cscArgs, string directory)
    {
        const string flag = "/additionalfile:";
        var index = cscArgs.FindIndex(arg =>
            arg.StartsWith(flag, StringComparison.Ordinal)
            && Path.GetFileName(arg) == DeclaredReferences
        );
        if (index < 0)
        {
            return;
        }
        var absolute = Path.Combine(directory, DeclaredReferences);
        File.WriteAllLines(
            absolute,
            File.ReadLines(cscArgs[index][flag.Length..])
                .Select(row => row.Split('\t', 2))
                .Select(row => $"{Path.GetFullPath(row[0])}\t{row[1]}")
        );
        cscArgs[index] = flag + absolute;
    }

    private static string? TakeOption(List<string> args, string option)
    {
        var index = args.IndexOf(option);
        if (index < 0 || index + 1 == args.Count)
        {
            return null;
        }
        var value = args[index + 1];
        args.RemoveRange(index, 2);
        return value;
    }

    private static string? FlagValue(IEnumerable<string> cscArgs, string flag)
    {
        foreach (var arg in cscArgs)
        {
            if (arg.StartsWith(flag, StringComparison.Ordinal))
            {
                return arg[flag.Length..];
            }
        }
        return null;
    }

    private static class Sarif
    {
        private static readonly HashSet<string> TimingKeys =
        [
            with(StringComparer.Ordinal),
            "analyzerExecutionTime",
            "executionTimeInSeconds",
            "executionTimeInPercentage",
        ];

        public static string Normalize(string json, string cwd)
        {
            var root = JsonNode.Parse(json) ?? throw new JsonException("the error log is empty");
            var prefix = new Uri(
                Path.TrimEndingDirectorySeparator(cwd) + Path.DirectorySeparatorChar
            ).AbsoluteUri;
            Walk(root, prefix);
            var options = new JsonSerializerOptions
            {
                WriteIndented = true,
                Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
            };
            return root.ToJsonString(options) + "\n";
        }

        private static void Walk(JsonNode? node, string prefix)
        {
            switch (node)
            {
                case JsonObject obj:
                    foreach (var key in obj.Select(entry => entry.Key).ToList())
                    {
                        if (TimingKeys.Contains(key))
                        {
                            obj.Remove(key);
                        }
                        else if (
                            key == "uri"
                            && obj[key] is JsonValue value
                            && value.TryGetValue<string>(out var uri)
                            && uri.StartsWith(
                                prefix,
                                OperatingSystem.IsWindows()
                                    ? StringComparison.OrdinalIgnoreCase
                                    : StringComparison.Ordinal
                            )
                        )
                        {
                            obj[key] = uri[prefix.Length..];
                        }
                        else
                        {
                            Walk(obj[key], prefix);
                        }
                    }
                    break;
                case JsonArray array:
                    foreach (var item in array)
                    {
                        Walk(item, prefix);
                    }
                    break;
            }
        }
    }

    private sealed class Compiler
    {
        private readonly string clientDir;
        private readonly MethodInfo run;
        private readonly Type loaderType;
        private object? loader;
        private readonly Dictionary<string, string> loaded = [];

        public Compiler(string cscDll)
        {
            clientDir = Path.GetDirectoryName(cscDll)!;
            var context = new CompilerContext(clientDir);
            var program = context
                .LoadFromAssemblyPath(cscDll)
                .GetType("Microsoft.CodeAnalysis.CSharp.CommandLine.Program", throwOnError: true)!;
            run =
                program.GetMethod(
                    "Run",
                    BindingFlags.Public | BindingFlags.Static,
                    new[]
                    {
                        typeof(string[]),
                        typeof(string),
                        typeof(string),
                        typeof(string),
                        typeof(string),
                        typeof(TextWriter),
                        context
                            .LoadFromAssemblyName(new AssemblyName("Microsoft.CodeAnalysis"))
                            .GetType(
                                "Microsoft.CodeAnalysis.IAnalyzerAssemblyLoader",
                                throwOnError: true
                            )!,
                    }
                )
                ?? throw new MissingMethodException(
                    "Microsoft.CodeAnalysis.CSharp.CommandLine.Program",
                    "Run"
                );
            loaderType = context
                .LoadFromAssemblyName(new AssemblyName("Microsoft.CodeAnalysis"))
                .GetType("Microsoft.CodeAnalysis.AnalyzerAssemblyLoader", throwOnError: true)!;
        }

        public int Run(
            List<string> args,
            string workingDir,
            TextWriter output,
            IReadOnlyDictionary<string, string> digests
        )
        {
            var current = new Dictionary<string, string>();
            var dirs = new HashSet<string>();
            foreach (var arg in args)
            {
                if (arg.StartsWith("/analyzer:", StringComparison.Ordinal))
                {
                    var path = arg["/analyzer:".Length..].Trim('"');
                    current[path] = digests.GetValueOrDefault(path, "");
                    dirs.Add(Path.GetDirectoryName(path) ?? "");
                }
            }
            foreach (var (path, digest) in digests)
            {
                if (dirs.Contains(Path.GetDirectoryName(path) ?? ""))
                {
                    current[path] = digest;
                }
            }
            var stale = loader == null;
            foreach (var (path, digest) in current)
            {
                if (
                    digest.Length == 0
                    || (loaded.TryGetValue(path, out var seen) && seen != digest)
                )
                {
                    stale = true;
                }
            }
            if (stale)
            {
                loader = Activator.CreateInstance(loaderType, nonPublic: true);
                loaded.Clear();
            }
            foreach (var (path, digest) in current)
            {
                loaded[path] = digest;
            }
            return (int)
                run.Invoke(
                    null,
                    new object?[]
                    {
                        args.ToArray(),
                        clientDir,
                        workingDir,
                        RuntimeEnvironment.GetRuntimeDirectory(),
                        Path.GetTempPath(),
                        output,
                        loader,
                    }
                )!;
        }
    }

    private sealed class CompilerContext(string directory) : AssemblyLoadContext("csc")
    {
        protected override Assembly? Load(AssemblyName name)
        {
            var path = Path.Combine(directory, name.Name + ".dll");
            return File.Exists(path) ? LoadFromAssemblyPath(path) : null;
        }
    }
}
