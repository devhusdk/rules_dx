using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.RegularExpressions;
using Docfx.Common;
using Docfx.Dotnet;
using Dx.Docs.DotnetSdk;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Dx.Docs.CsharpApi;

public static partial class Program
{
    private const string Schema = "dx.dotnet-api/1";

    private sealed class Context
    {
        public string Assembly = "";
        public List<string> Srcs = [];
        public List<string> Defines = [];
        public bool AllowUnsafe;
        public bool NullableAnnotations;
        public List<string> References = [];
        public List<string> FrameworkRefs = [];
        public string OwnRef = "";
    }

    private sealed class Failure : Exception
    {
        public Failure() { }

        public Failure(string message)
            : base(message) { }

        public Failure(string message, Exception innerException)
            : base(message, innerException) { }
    }

    public static int Main(string[] args)
    {
        string? workDirectory = Environment.GetEnvironmentVariable("DX_DRIVER_CWD");
        if (!string.IsNullOrEmpty(workDirectory))
        {
            Directory.SetCurrentDirectory(workDirectory);
        }
        string contextPath = "";
        string outPath = "";
        string scratch = "";
        for (int i = 0; i + 1 < args.Length; i += 2)
        {
            switch (args[i])
            {
                case "--context":
                    contextPath = args[i + 1];
                    break;
                case "--out":
                    outPath = args[i + 1];
                    break;
                case "--scratch":
                    scratch = args[i + 1];
                    break;
                default:
                    Console.Error.WriteLine("csharp_api: unknown argument " + args[i]);
                    return 2;
            }
        }
        if (contextPath.Length == 0 || outPath.Length == 0 || scratch.Length == 0)
        {
            Console.Error.WriteLine("usage: csharp_api --context FILE --scratch DIR --out FILE");
            return 2;
        }
        try
        {
            string json = Run(ReadContext(contextPath), scratch);
            File.WriteAllText(outPath, json, new UTF8Encoding(false));
            return 0;
        }
        catch (Failure failure)
        {
            Console.Error.WriteLine("csharp_api: " + failure.Message);
            return 1;
        }
    }

    private static Context ReadContext(string path)
    {
        using JsonDocument document = JsonDocument.Parse(File.ReadAllText(path));
        JsonElement root = document.RootElement;
        Context context = new()
        {
            Assembly = Text(root.GetProperty("assembly")),
            Srcs = Strings(root, "srcs"),
            Defines = Strings(root, "defines"),
            AllowUnsafe = root.GetProperty("allow_unsafe_blocks").GetBoolean(),
            NullableAnnotations = root.GetProperty("nullable_annotations").GetBoolean(),
            References = DependencyRefs(root),
            FrameworkRefs = Strings(root, "framework_refs"),
            OwnRef = Text(root.GetProperty("own_ref")),
        };
        return context;
    }

    // The refs file lists every dependency ref once in build order; framework refs are dropped
    // by basename and the rest sorted, so the reference set does not depend on the graph shape.
    private static List<string> DependencyRefs(JsonElement root)
    {
        HashSet<string> framework = new(
            Strings(root, "framework_ref_names"),
            StringComparer.Ordinal
        );
        return File.ReadAllLines(Text(root.GetProperty("refs_file")))
            .Where(line => line.Length > 0 && !framework.Contains(Path.GetFileName(line)))
            .Distinct(StringComparer.Ordinal)
            .OrderBy(line => line, StringComparer.Ordinal)
            .ToList();
    }

    private static string Text(JsonElement element)
    {
        return element.GetString()
            ?? throw new Failure("the context holds a null where it needs a string");
    }

    private static List<string> Strings(JsonElement root, string name)
    {
        List<string> values = [];
        foreach (JsonElement element in root.GetProperty(name).EnumerateArray())
        {
            values.Add(Text(element));
        }
        return values;
    }

    // Why: a package built for an older framework unifies its assembly references, which csc reports and the SDK silences.
    [GeneratedRegex("^warning CS170[12]:")]
    private static partial Regex CompilerDefaultNoWarn();

    private sealed class DiagnosticListener : ILoggerListener
    {
        public readonly List<string> Messages = [];

        public void WriteLine(ILogItem item)
        {
            if (
                item.LogLevel is LogLevel.Warning or LogLevel.Error
                && !CompilerDefaultNoWarn().IsMatch(item.Message)
            )
            {
                string where = string.IsNullOrEmpty(item.File)
                    ? ""
                    : item.File
                        + (string.IsNullOrEmpty(item.Line) ? "" : "(" + item.Line + ")")
                        + ": ";
                Messages.Add(
                    "  "
                        + (item.LogLevel == LogLevel.Error ? "error" : "warning")
                        + ": "
                        + where
                        + item.Message
                );
            }
        }

        public void Flush() { }

        public void Dispose() { }
    }

    private static string Run(Context context, string scratch)
    {
        if (context.Srcs.Count == 0)
        {
            throw new Failure("the library has no C# sources");
        }
        string root = Path.GetFullPath(scratch);
        if (Directory.Exists(root))
        {
            Directory.Delete(root, true);
        }
        string work = Path.Combine(root, "work");
        string api = Path.Combine(root, "api");
        Directory.CreateDirectory(work);
        Directory.CreateDirectory(api);
        string fakeRoot = Path.Combine(
            Path.GetTempPath(),
            "dx-csharp-api-" + Environment.ProcessId.ToString(CultureInfo.InvariantCulture)
        );
        try
        {
            ReferenceSdk.Create(fakeRoot, context.FrameworkRefs);
            Environment.SetEnvironmentVariable("DOTNET_ROOT", fakeRoot);
            Environment.SetEnvironmentVariable(
                "PATH",
                fakeRoot + Path.PathSeparator + Environment.GetEnvironmentVariable("PATH")
            );
            string cwd = Directory.GetCurrentDirectory();
            string configPath = Path.Combine(work, "docfx.json");
            File.WriteAllText(
                configPath,
                DocfxConfig(context, CopySources(context, Path.Combine(work, "src")), cwd, api),
                new UTF8Encoding(false)
            );
            using DiagnosticListener listener = new();
            Logger.RegisterListener(listener);
            try
            {
                DotnetApiCatalog
                    .GenerateManagedReferenceYamlFiles(configPath)
                    .GetAwaiter()
                    .GetResult();
            }
            finally
            {
                Logger.UnregisterListener(listener);
            }
            if (listener.Messages.Count > 0)
            {
                throw new Failure("docfx reported:\n" + string.Join("\n", listener.Messages));
            }
            List<Entry> items = ReadItems(api, context);
            CrossCheck(context, items);
            Locate(context, items);
            return Render(context, items);
        }
        finally
        {
            try
            {
                if (Directory.Exists(fakeRoot))
                {
                    Directory.Delete(fakeRoot, true);
                }
                Directory.Delete(root, true);
            }
            catch (IOException) { }
        }
    }

    // Why: docfx compiles the sources itself and has no setting for the nullable context, so each copy states it.
    // CS8632 is off because #nullable restore goes back to docfx's own default, which is disabled.
    private static string CopySources(Context context, string directory)
    {
        Directory.CreateDirectory(directory);
        string nullable = context.NullableAnnotations ? "enable" : "disable";
        for (int i = 0; i < context.Srcs.Count; i++)
        {
            string src = context.Srcs[i];
            string head =
                "#nullable "
                + nullable
                + " annotations\n#pragma warning disable CS8632\n#line 1 \""
                + src.Replace('\\', '/')
                + "\"\n";
            File.WriteAllText(
                Path.Combine(directory, i.ToString(CultureInfo.InvariantCulture) + ".cs"),
                head + File.ReadAllText(src),
                new UTF8Encoding(false)
            );
        }
        return directory;
    }

    private static string DocfxConfig(Context context, string sources, string cwd, string api)
    {
        using MemoryStream stream = new();
        using (Utf8JsonWriter writer = new(stream))
        {
            writer.WriteStartObject();
            writer.WriteStartArray("metadata");
            writer.WriteStartObject();
            WriteMapping(writer, "src", sources, ["*.cs"]);
            if (context.References.Count > 0)
            {
                WriteMapping(writer, "references", cwd, context.References);
            }
            writer.WriteString("output", api);
            writer.WriteString("outputFormat", "mref");
            writer.WriteBoolean("disableGitFeatures", true);
            writer.WriteBoolean("noRestore", true);
            writer.WriteString("codeSourceBasePath", cwd);
            writer.WriteStartObject("properties");
            writer.WriteString("DefineConstants", string.Join(";", context.Defines));
            writer.WriteString("AllowUnsafeBlocks", context.AllowUnsafe ? "true" : "false");
            writer.WriteEndObject();
            writer.WriteEndObject();
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray());
    }

    private static void WriteMapping(
        Utf8JsonWriter writer,
        string name,
        string cwd,
        List<string> files
    )
    {
        writer.WriteStartArray(name);
        writer.WriteStartObject();
        writer.WriteString("src", cwd);
        writer.WriteStartArray("files");
        foreach (string file in files)
        {
            writer.WriteStringValue(file.Replace('\\', '/'));
        }
        writer.WriteEndArray();
        writer.WriteEndObject();
        writer.WriteEndArray();
    }

    private sealed class Entry
    {
        public string DocId = "";
        public string Kind = "";
        public string Name = "";
        public string DisplayName = "";
        public string Parent = "";
        public string Signature = "";
        public string Summary = "";
        public string Remarks = "";
        public List<string[]> Params = [];
        public string[]? Returns;
        public List<string> Examples = [];
        public string File = "";
        public int Line;
        public List<string> Implements = [];
        public string Uid = "";
        public string ParentUid = "";
        public List<string> ImplementsUids = [];
    }

    private static object? Get(object? node, string key)
    {
        if (node is IDictionary map && map.Contains(key))
        {
            return map[key];
        }
        return null;
    }

    private static string Str(object? node, string key)
    {
        return Invariant(Get(node, key));
    }

    private static string Invariant(object? value)
    {
        return Convert.ToString(value, CultureInfo.InvariantCulture) ?? "";
    }

    private static List<object?> Seq(object? node, string key)
    {
        List<object?> values = [];
        if (Get(node, key) is IList list)
        {
            foreach (object? element in list)
            {
                values.Add(element);
            }
        }
        return values;
    }

    private static List<Entry> ReadItems(string api, Context context)
    {
        List<Entry> entries = [];
        List<string> files = Directory
            .GetFiles(api, "*.yml")
            .OrderBy(f => f, StringComparer.Ordinal)
            .ToList();
        foreach (string file in files)
        {
            if (Path.GetFileName(file) == "toc.yml")
            {
                continue;
            }
            object? document = YamlUtility.Deserialize<object>(file);
            foreach (object? item in Seq(document, "items"))
            {
                string commentId = Str(item, "commentId");
                if (
                    commentId.Length == 0
                    || commentId.StartsWith("Overload:", StringComparison.Ordinal)
                )
                {
                    continue;
                }
                entries.Add(ReadItem(item, commentId, context));
            }
        }
        Dictionary<string, string> byUid = [with(StringComparer.Ordinal)];
        foreach (Entry entry in entries)
        {
            byUid[entry.Uid] = entry.DocId;
        }
        HashSet<string> enumTypes = new(
            entries.Where(e => e.Kind == "enum").Select(e => e.DocId),
            StringComparer.Ordinal
        );
        foreach (Entry entry in entries)
        {
            if (
                entry.ParentUid.Length > 0
                && byUid.TryGetValue(entry.ParentUid, out string? parent)
            )
            {
                entry.Parent = parent;
                if (
                    entry.Kind == "field"
                    && parent.StartsWith("T:", StringComparison.Ordinal)
                    && enumTypes.Contains(parent)
                )
                {
                    entry.Kind = "enum_field";
                }
            }
            foreach (string uid in entry.ImplementsUids)
            {
                if (byUid.TryGetValue(uid, out string? target))
                {
                    entry.Implements.Add(target);
                }
            }
        }
        entries.Sort((a, b) => string.CompareOrdinal(a.DocId, b.DocId));
        return entries;
    }

    private static Entry ReadItem(object? item, string commentId, Context context)
    {
        Entry entry = new()
        {
            DocId = commentId,
            Uid = Str(item, "uid"),
            ParentUid = Str(item, "parent"),
        };
        string name = Str(item, "name");
        string type = Str(item, "type");
        entry.DisplayName = name;
        entry.Name = ShortName(name, type);
        entry.Kind = Kind(type, name, Str(Get(item, "syntax"), "content"), commentId);
        object? syntax = Get(item, "syntax");
        entry.Signature =
            entry.Kind == "namespace" ? "namespace " + name : Str(syntax, "content").Trim();
        entry.Summary = Clean(Str(item, "summary"));
        entry.Remarks = Clean(Str(item, "remarks"));
        foreach (object? example in Seq(item, "example"))
        {
            entry.Examples.Add(Clean(Invariant(example)));
        }
        foreach (object? parameter in Seq(syntax, "parameters"))
        {
            entry.Params.Add(
                new[]
                {
                    Str(parameter, "id"),
                    TypeText(Str(parameter, "type")),
                    Clean(Str(parameter, "description")),
                }
            );
        }
        object? returns = Get(syntax, "return");
        if (returns != null)
        {
            entry.Returns = new[]
            {
                TypeText(Str(returns, "type")),
                Clean(Str(returns, "description")),
            };
        }
        foreach (object? implemented in Seq(item, "implements"))
        {
            entry.ImplementsUids.Add(Invariant(implemented));
        }
        object? source = Get(item, "source");
        string path = Str(source, "path");
        if (path.Length > 0)
        {
            entry.File = ResolveSource(path, context, commentId);
            entry.Line = int.Parse(Str(source, "startLine"), CultureInfo.InvariantCulture);
        }
        return entry;
    }

    private static string ShortName(string name, string type)
    {
        if (type == "Namespace")
        {
            return name;
        }
        int paren = name.IndexOf('(', StringComparison.Ordinal);
        if (paren >= 0)
        {
            name = name[..paren];
        }
        int bracket = name.IndexOf('[', StringComparison.Ordinal);
        if (bracket >= 0)
        {
            name = name[..bracket];
        }
        return name;
    }

    private static string Kind(string type, string name, string content, string commentId)
    {
        return type switch
        {
            "Namespace" => "namespace",
            "Class" => "class",
            "Struct" => "struct",
            "Interface" => "interface",
            "Enum" => "enum",
            "Delegate" => "delegate",
            "Constructor" => "constructor",
            "Method" => "method",
            "Event" => "event",
            "Operator" => "operator",
            "Property" => name.Contains('[', StringComparison.Ordinal) ? "indexer" : "property",
            "Field" => ConstModifier().IsMatch(content) ? "const" : "field",
            _ => throw new Failure(
                "'" + commentId + "' has the unsupported docfx type '" + type + "'"
            ),
        };
    }

    private static string ResolveSource(string path, Context context, string commentId)
    {
        string normal = path.Replace('\\', '/');
        string full = Path.GetFullPath(path.Replace('\\', Path.DirectorySeparatorChar));
        foreach (string src in context.Srcs)
        {
            string exec = src.Replace('\\', '/');
            if (
                normal == exec
                || normal.EndsWith("/" + exec, StringComparison.Ordinal)
                || full == Path.GetFullPath(src)
            )
            {
                return exec;
            }
        }
        throw new Failure(
            "'" + commentId + "' is declared in '" + path + "', which is not a declared source"
        );
    }

    private static string TypeText(string uid)
    {
        return WebUtility.UrlDecode(uid);
    }

    private static string Display(string uid)
    {
        string text = WebUtility.UrlDecode(uid);
        int paren = text.IndexOf('(', StringComparison.Ordinal);
        if (paren >= 0)
        {
            text = text[..paren];
        }
        int dot = text.LastIndexOf('.', StringComparison.Ordinal);
        return dot >= 0 ? text[(dot + 1)..] : text;
    }

    private static string Clean(string text)
    {
        text = CrossReference().Replace(text, m => "`" + Display(m.Groups[1].Value) + "`");
        text = ParameterReference().Replace(text, "`$1`");
        return text.Replace("\r\n", "\n", StringComparison.Ordinal).Trim();
    }

    [GeneratedRegex(@"\bconst\b")]
    private static partial Regex ConstModifier();

    [GeneratedRegex("<xref href=\"([^\"]*)\"[^>]*>(</xref>)?")]
    private static partial Regex CrossReference();

    [GeneratedRegex("<code class=\"(?:paramref|typeparamref)\">([^<]*)</code>")]
    private static partial Regex ParameterReference();

    private static void CrossCheck(Context context, List<Entry> items)
    {
        if (items.Count == 0)
        {
            throw new Failure("the library has no public API; docfx found no items");
        }
        List<MetadataReference> references = [];
        foreach (string path in context.FrameworkRefs.Concat(context.References))
        {
            references.Add(MetadataReference.CreateFromFile(path));
        }
        MetadataReference own = MetadataReference.CreateFromFile(context.OwnRef);
        references.Add(own);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "dx-ref-check",
            references: references,
            options: new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                metadataImportOptions: MetadataImportOptions.Public
            )
        );
        if (compilation.GetAssemblyOrModuleSymbol(own) is not IAssemblySymbol assembly)
        {
            throw new Failure("'" + context.OwnRef + "' is not an assembly");
        }
        HashSet<string> expected = [with(StringComparer.Ordinal)];
        CollectNamespace(assembly.GlobalNamespace, expected);
        HashSet<string> actual = new(items.Select(i => i.DocId), StringComparer.Ordinal);
        HashSet<string> implicitIds = [with(StringComparer.Ordinal)];
        CollectImplicit(SourceCompilation(context).Assembly.GlobalNamespace, implicitIds);
        expected.RemoveWhere(id => implicitIds.Contains(id) && !actual.Contains(id));
        List<string> missing = expected
            .Where(id => !actual.Contains(id))
            .OrderBy(id => id, StringComparer.Ordinal)
            .ToList();
        List<string> extra = actual
            .Where(id => !expected.Contains(id))
            .OrderBy(id => id, StringComparer.Ordinal)
            .ToList();
        if (missing.Count > 0 || extra.Count > 0)
        {
            throw new Failure(
                "docfx and the compiled reference assembly disagree about the public API; missing from docfx: ["
                    + string.Join(", ", missing)
                    + "]; not in the assembly: ["
                    + string.Join(", ", extra)
                    + "]"
            );
        }
    }

    private static void CollectImplicit(INamespaceOrTypeSymbol container, HashSet<string> ids)
    {
        foreach (ISymbol member in container.GetMembers())
        {
            if (
                member is INamespaceOrTypeSymbol nested
                && !(member is INamedTypeSymbol type && type.IsImplicitlyDeclared)
            )
            {
                CollectImplicit(nested, ids);
            }
            if (member.IsImplicitlyDeclared)
            {
                AddId(member, ids);
            }
        }
    }

    private static void AddId(ISymbol symbol, HashSet<string> ids)
    {
        string? id = symbol.GetDocumentationCommentId();
        if (id != null)
        {
            ids.Add(id);
        }
    }

    private static CSharpCompilation SourceCompilation(Context context)
    {
        CSharpParseOptions parse = new(
            LanguageVersion.Latest,
            DocumentationMode.Parse,
            SourceCodeKind.Regular,
            context.Defines
        );
        List<SyntaxTree> trees = [];
        foreach (string src in context.Srcs)
        {
            trees.Add(CSharpSyntaxTree.ParseText(File.ReadAllText(src), parse, src));
        }
        List<MetadataReference> references = [];
        foreach (string path in context.FrameworkRefs.Concat(context.References))
        {
            references.Add(MetadataReference.CreateFromFile(path));
        }
        return CSharpCompilation.Create(
            "dx-source-locate",
            trees,
            references,
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                allowUnsafe: context.AllowUnsafe
            )
        );
    }

    private static void Locate(Context context, List<Entry> items)
    {
        CSharpCompilation compilation = SourceCompilation(context);
        foreach (Entry entry in items)
        {
            if (entry.DocId.StartsWith("N:", StringComparison.Ordinal) || entry.File.Length > 0)
            {
                continue;
            }
            ISymbol? symbol = DocumentationCommentId.GetFirstSymbolForDeclarationId(
                entry.DocId,
                compilation
            );
            Location? location = symbol?.Locations.FirstOrDefault(l => l.IsInSource);
            if (location?.SourceTree is not SyntaxTree tree)
            {
                throw new Failure("'" + entry.DocId + "' has no source location");
            }
            FileLinePositionSpan span = location.GetLineSpan();
            entry.File = tree.FilePath.Replace('\\', '/');
            entry.Line = span.StartLinePosition.Line + 1;
        }
    }

    private static bool Visible(ISymbol symbol)
    {
        return symbol.DeclaredAccessibility
            is Accessibility.Public
                or Accessibility.Protected
                or Accessibility.ProtectedOrInternal;
    }

    private static void CollectNamespace(INamespaceSymbol ns, HashSet<string> ids)
    {
        foreach (ISymbol member in ns.GetMembers())
        {
            if (member is INamespaceSymbol child)
            {
                CollectNamespace(child, ids);
            }
            else if (
                member is INamedTypeSymbol type
                && type.DeclaredAccessibility == Accessibility.Public
            )
            {
                AddId(type.ContainingNamespace, ids);
                CollectType(type, ids);
            }
        }
    }

    private static void CollectType(INamedTypeSymbol type, HashSet<string> ids)
    {
        AddId(type, ids);
        if (type.TypeKind == TypeKind.Delegate)
        {
            return;
        }
        foreach (ISymbol member in type.GetMembers())
        {
            if (!Visible(member))
            {
                continue;
            }
            if (member is INamedTypeSymbol nested)
            {
                CollectType(nested, ids);
                continue;
            }
            if (
                member is IMethodSymbol
                {
                    MethodKind: MethodKind.PropertyGet
                        or MethodKind.PropertySet
                        or MethodKind.EventAdd
                        or MethodKind.EventRemove
                        or MethodKind.EventRaise
                        or MethodKind.StaticConstructor
                        or MethodKind.ExplicitInterfaceImplementation
                }
            )
            {
                continue;
            }
            if (
                member is IMethodSymbol method
                && method.MethodKind == MethodKind.Constructor
                && method.Parameters.Length == 0
                && (type.TypeKind == TypeKind.Struct || type.TypeKind == TypeKind.Enum)
            )
            {
                continue;
            }
            if (member.Name == "value__")
            {
                continue;
            }
            AddId(member, ids);
        }
    }

    private static string Render(Context context, List<Entry> items)
    {
        using MemoryStream stream = new();
        JsonWriterOptions options = new()
        {
            Indented = true,
            NewLine = "\n",
            Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        };
        using (Utf8JsonWriter writer = new(stream, options))
        {
            writer.WriteStartObject();
            writer.WriteString("schema", Schema);
            writer.WriteString("language", "csharp");
            writer.WriteString("assembly", context.Assembly);
            writer.WriteStartArray("items");
            foreach (Entry entry in items)
            {
                WriteEntry(writer, entry);
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(stream.ToArray()) + "\n";
    }

    private static void WriteEntry(Utf8JsonWriter writer, Entry entry)
    {
        writer.WriteStartObject();
        writer.WriteString("doc_id", entry.DocId);
        writer.WriteString("kind", entry.Kind);
        writer.WriteString("name", entry.Name);
        writer.WriteString("display_name", entry.DisplayName);
        if (entry.Parent.Length == 0)
        {
            writer.WriteNull("parent_doc_id");
        }
        else
        {
            writer.WriteString("parent_doc_id", entry.Parent);
        }
        writer.WriteString("signature", entry.Signature);
        writer.WriteString("summary", entry.Summary);
        writer.WriteString("remarks", entry.Remarks);
        writer.WriteStartArray("params");
        foreach (string[] parameter in entry.Params)
        {
            writer.WriteStartObject();
            writer.WriteString("name", parameter[0]);
            writer.WriteString("type", parameter[1]);
            writer.WriteString("doc", parameter[2]);
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        if (entry.Returns == null)
        {
            writer.WriteNull("returns");
        }
        else
        {
            writer.WriteStartObject("returns");
            writer.WriteString("type", entry.Returns[0]);
            writer.WriteString("doc", entry.Returns[1]);
            writer.WriteEndObject();
        }
        writer.WriteStartArray("examples");
        foreach (string example in entry.Examples)
        {
            writer.WriteStringValue(example);
        }
        writer.WriteEndArray();
        writer.WriteString("file", entry.File);
        writer.WriteNumber("line", entry.Line);
        writer.WriteStartArray("implements");
        foreach (string target in entry.Implements.OrderBy(t => t, StringComparer.Ordinal))
        {
            writer.WriteStringValue(target);
        }
        writer.WriteEndArray();
        writer.WriteEndObject();
    }
}
