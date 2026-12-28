using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;

internal static class StartupHook
{
    private sealed class Framework
    {
        public string[] Runners { get; set; }
        public string TestAssembly { get; set; }
        public string[] TestAttributes { get; set; }
        public string CustomFramework { get; set; }
        public bool OnlyEntryAssembly { get; set; }
        public bool OnlyPublicClasses { get; set; }
    }

    private static readonly Framework[] Frameworks =
    {
        new Framework
        {
            Runners = new[] { "xunit.v3.runner.inproc.console" },
            TestAssembly = "xunit.v3.",
            TestAttributes = new[] { "Xunit.v3.IFactAttribute" },
            CustomFramework = "Xunit.v3.ITestFrameworkAttribute",
            OnlyEntryAssembly = true,
            OnlyPublicClasses = true,
        },
        new Framework
        {
            Runners = new[] { "xunit.execution." },
            TestAssembly = "xunit.core",
            TestAttributes = new[] { "Xunit.FactAttribute" },
            CustomFramework = "Xunit.Sdk.ITestFrameworkAttribute",
            OnlyPublicClasses = true,
        },
        new Framework
        {
            Runners = new[] { "nunitlite", "nunit.engine" },
            TestAssembly = "nunit.framework",
            TestAttributes = new[]
            {
                "NUnit.Framework.Interfaces.ITestBuilder",
                "NUnit.Framework.Interfaces.ISimpleTestBuilder",
            },
        },
    };

    private const BindingFlags AnyMethod =
        BindingFlags.Public
        | BindingFlags.NonPublic
        | BindingFlags.Instance
        | BindingFlags.Static
        | BindingFlags.FlattenHierarchy;

    public static void Initialize()
    {
        UseRunfilesBaseDirectory();
        AppDomain.CurrentDomain.ProcessExit += OnExit;
    }

    private static void UseRunfilesBaseDirectory()
    {
        string runfiles = Environment.GetEnvironmentVariable("TEST_SRCDIR");
        string workspace = Environment.GetEnvironmentVariable("TEST_WORKSPACE");
        string built = AppContext.BaseDirectory.Replace('\\', '/');
        int output = built.LastIndexOf("/bazel-out/", StringComparison.Ordinal);
        int bin = output < 0 ? -1 : built.IndexOf("/bin/", output, StringComparison.Ordinal);
        if (runfiles == null || workspace == null || bin < 0)
        {
            return;
        }

        string relative = built.Substring(bin + "/bin/".Length);
        string declared = relative.StartsWith("external/", StringComparison.Ordinal)
            ? Path.Combine(runfiles, relative.Substring("external/".Length))
            : Path.Combine(runfiles, workspace, relative);
        if (Directory.Exists(declared))
        {
            AppDomain.CurrentDomain.SetData("APP_CONTEXT_BASE_DIRECTORY", declared);
        }
    }

    private static void OnExit(object sender, EventArgs args)
    {
        if (Environment.ExitCode != 0)
        {
            return;
        }

        if (AppContext.TryGetSwitch("RulesDx.TestsRunning", out bool running) && running)
        {
            Fail(
                ": the process ended before every test had run. Remove the call of Environment.Exit."
            );
            return;
        }

        Assembly[] loaded = AppDomain.CurrentDomain.GetAssemblies();
        Framework[] ran = Frameworks
            .Where(framework =>
                framework.Runners.Any(runner =>
                    loaded.Any(assembly => IsNamed(assembly.GetName(), runner))
                )
            )
            .ToArray();
        if (
            ran.Length == 0
            || ran.Any(framework =>
                Users(framework, loaded).Any(assembly => ContainsTests(assembly, framework))
            )
        )
        {
            return;
        }

        Fail(" contains no tests. Add one, or remove the target.");
    }

    private static void Fail(string reason)
    {
        using (StreamWriter error = new StreamWriter(Console.OpenStandardError()))
        {
            error.WriteLine(Environment.GetEnvironmentVariable("TEST_TARGET") + reason);
        }

        Environment.ExitCode = 1;
    }

    private static bool IsNamed(AssemblyName assembly, string prefix) =>
        assembly.Name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase);

    private static HashSet<Assembly> Users(Framework framework, Assembly[] loaded)
    {
        ILookup<string, Assembly> referrers = loaded
            .SelectMany(assembly =>
                assembly
                    .GetReferencedAssemblies()
                    .Select(reference => (reference.Name, Assembly: assembly))
            )
            .ToLookup(
                reference => reference.Name,
                reference => reference.Assembly,
                StringComparer.OrdinalIgnoreCase
            );
        HashSet<Assembly> users = new HashSet<Assembly>();
        Queue<string> names = new Queue<string>(
            referrers
                .Select(group => group.Key)
                .Where(name =>
                    name.StartsWith(framework.TestAssembly, StringComparison.OrdinalIgnoreCase)
                )
        );
        while (names.Count > 0)
        {
            foreach (Assembly user in referrers[names.Dequeue()].Where(users.Add))
            {
                names.Enqueue(user.GetName().Name);
            }
        }

        return users;
    }

    private static bool ContainsTests(Assembly assembly, Framework framework) =>
        (!framework.OnlyEntryAssembly || assembly == Assembly.GetEntryAssembly())
        && (
            assembly.GetCustomAttributes(true).Any(value => Is(value, framework.CustomFramework))
            || LoadableTypes(assembly)
                .Where(type => type.IsClass && (!type.IsAbstract || type.IsSealed))
                .Where(type => type.IsVisible || !framework.OnlyPublicClasses)
                .SelectMany(type => type.GetMethods(AnyMethod))
                .SelectMany(method => method.GetCustomAttributes(true))
                .Any(value => framework.TestAttributes.Any(name => Is(value, name)))
        );

    private static IEnumerable<Type> LoadableTypes(Assembly assembly)
    {
        try
        {
            return assembly.GetTypes();
        }
        catch (ReflectionTypeLoadException exception)
        {
            return exception.Types.Where(type => type != null);
        }
    }

    private static bool Is(object value, string name)
    {
        for (Type type = value.GetType(); type != null; type = type.BaseType)
        {
            if (type.FullName == name)
            {
                return true;
            }
        }

        return value.GetType().GetInterfaces().Any(type => type.FullName == name);
    }
}
