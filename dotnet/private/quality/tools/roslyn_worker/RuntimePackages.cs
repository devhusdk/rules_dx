using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Dx.Quality.Roslyn;

internal static class RuntimePackages
{
    private const string UnusedReference = "RT0001";

    public static (int ExitCode, string Output) Handle(IReadOnlyList<string> args)
    {
        if (args.Count != 6)
        {
            return (
                1,
                "roslyn_worker: usage: --runtime_packages DECLARED CLOSURE SARIF PROGRAM OUT\n"
            );
        }
        try
        {
            File.WriteAllText(
                args[5],
                WithoutRuntimeOnly(
                    File.ReadAllText(args[1]),
                    File.ReadLines(args[2]),
                    File.ReadAllText(args[3]),
                    args[4]
                )
            );
            return (0, "");
        }
        catch (Exception err)
            when (err
                    is IOException
                        or UnauthorizedAccessException
                        or JsonException
                        or BadImageFormatException
            )
        {
            return (1, $"roslyn_worker: finding the unused packages: {err.Message}\n");
        }
    }

    private static string WithoutRuntimeOnly(
        string declaredDeps,
        IEnumerable<string> closure,
        string sarif,
        string program
    )
    {
        var root = JsonNode.Parse(declaredDeps) ?? throw new JsonException("no declared deps");
        var unused = UnusedLabels(sarif);
        var sections = Sections(closure);
        var candidates = sections
            .Where(found => found.Package && unused.Contains(found.Label))
            .ToList();
        if (candidates.Count == 0)
        {
            return root.ToJsonString() + "\n";
        }
        var compiled = File.ReadAllBytes(program).Length > 0;
        var facts = new Dictionary<string, Facts>(StringComparer.Ordinal);
        var kept = sections
            .Except(candidates)
            .SelectMany(found => found.Files)
            .ToHashSet(StringComparer.Ordinal);
        var all = sections.SelectMany(found => found.Files).Append(program).ToHashSet();
        var loadable = candidates
            .Where(section =>
            {
                var own = section.Files.Where(file => !kept.Contains(file)).ToHashSet();
                return !compiled || MayLoad(ReadAll(all.Except(own), facts), ReadAll(own, facts));
            })
            .Select(section => section.Label)
            .ToHashSet(StringComparer.Ordinal);
        root["deps"]!
            .AsArray()
            .RemoveAll(dep => loadable.Contains(dep!["label"]!.GetValue<string>()));
        return root.ToJsonString() + "\n";
    }

    private static bool MayLoad(List<Facts> others, List<Facts> own)
    {
        var otherNames = Names(others);
        var ownNames = Names(own);
        return own.Any(found => found.References.Overlaps(otherNames))
            || others.Any(found =>
                found.References.Overlaps(ownNames)
                || ownNames.Any(name => found.Texts.Any(text => Mentions(text, name)))
            );
    }

    private static HashSet<string> Names(List<Facts> assemblies) =>
        assemblies
            .Where(found => found.Name.Length > 0)
            .Select(found => found.Name)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);

    private static bool Mentions(string text, string name)
    {
        if (text.Contains(name, StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        var last = name.LastIndexOf('.', StringComparison.Ordinal);
        if (last <= 0 || name.IndexOf('.', StringComparison.Ordinal) == last)
        {
            return false;
        }
        var prefix = name[..(last + 1)];
        for (
            var at = text.IndexOf(prefix, StringComparison.OrdinalIgnoreCase);
            at >= 0;
            at = text.IndexOf(prefix, at + 1, StringComparison.OrdinalIgnoreCase)
        )
        {
            var end = at + prefix.Length;
            if (end == text.Length || !char.IsLetterOrDigit(text[end]))
            {
                return true;
            }
        }
        return false;
    }

    private static HashSet<string> UnusedLabels(string sarif)
    {
        const string prefix = "Reference ";
        const string suffix = " can be removed";
        return (JsonNode.Parse(sarif)?["runs"]?.AsArray() ?? [])
            .SelectMany(run => run?["results"]?.AsArray() ?? [])
            .Where(result => (string?)result?["ruleId"] == UnusedReference)
            .Select(result => (string?)result?["message"]?["text"] ?? "")
            .Where(text =>
                text.StartsWith(prefix, StringComparison.Ordinal)
                && text.EndsWith(suffix, StringComparison.Ordinal)
            )
            .Select(text => text[prefix.Length..^suffix.Length])
            .ToHashSet(StringComparer.Ordinal);
    }

    private static List<Section> Sections(IEnumerable<string> closure)
    {
        var sections = new List<Section>();
        foreach (var line in closure)
        {
            var row = line.Split('\t', 2);
            if (row[0] == "file")
            {
                sections[^1].Files.Add(row[1]);
            }
            else
            {
                sections.Add(new Section(row[0] == "package", row[1], []));
            }
        }
        return sections;
    }

    private static bool IsAssembly(string file) =>
        file.EndsWith(".dll", StringComparison.OrdinalIgnoreCase)
        || file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase);

    private static List<Facts> ReadAll(IEnumerable<string> files, Dictionary<string, Facts> facts)
    {
        var found = new List<Facts>();
        foreach (var file in files)
        {
            if (!facts.TryGetValue(file, out var read))
            {
                read = IsAssembly(file)
                    ? ReadAssembly(file)
                    : new Facts("", [], [File.ReadAllText(file)]);
                facts[file] = read;
            }
            found.Add(read);
        }
        return found;
    }

    private static Facts ReadAssembly(string file)
    {
        using var stream = File.OpenRead(file);
        using var image = new PEReader(stream);
        if (!image.HasMetadata)
        {
            return new Facts("", [], []);
        }
        var metadata = image.GetMetadataReader();
        var name = metadata.IsAssembly
            ? metadata.GetString(metadata.GetAssemblyDefinition().Name)
            : "";
        var references = metadata
            .AssemblyReferences.Select(handle =>
                metadata.GetString(metadata.GetAssemblyReference(handle).Name)
            )
            .ToHashSet(StringComparer.OrdinalIgnoreCase);
        var texts = new List<string>();
        for (
            var handle = metadata.GetNextHandle(default(UserStringHandle));
            !handle.IsNil;
            handle = metadata.GetNextHandle(handle)
        )
        {
            texts.Add(metadata.GetUserString(handle));
        }
        texts.AddRange(
            metadata
                .CustomAttributes.Select(handle => metadata.GetCustomAttribute(handle).Value)
                .Where(value => !value.IsNil)
                .Select(value => Encoding.UTF8.GetString(metadata.GetBlobBytes(value)))
        );
        return new Facts(name, references, texts);
    }

    private sealed record Section(bool Package, string Label, List<string> Files);

    private sealed record Facts(string Name, HashSet<string> References, List<string> Texts);
}
