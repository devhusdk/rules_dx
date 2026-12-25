using System;
using System.Linq;
using System.Reflection;

/// <summary>Fails an xUnit v3 test program whose assembly declares no test.</summary>
internal static class StartupHook
{
    private const string Runner = "xunit.v3.runner.inproc.console";

    private const BindingFlags AnyMethod =
        BindingFlags.Public
        | BindingFlags.NonPublic
        | BindingFlags.Instance
        | BindingFlags.Static
        | BindingFlags.FlattenHierarchy;

    /// <summary>The runtime calls this before Main.</summary>
    public static void Initialize() => AppDomain.CurrentDomain.ProcessExit += OnExit;

    private static void OnExit(object sender, EventArgs args)
    {
        if (Environment.ExitCode != 0 || !RanXunit() || ContainsTests(Assembly.GetEntryAssembly()))
        {
            return;
        }

        Console.Error.WriteLine(
            Environment.GetEnvironmentVariable("TEST_TARGET")
                + " contains no tests. Add one, or remove the target."
        );
        Environment.ExitCode = 1;
    }

    private static bool RanXunit() =>
        AppDomain.CurrentDomain.GetAssemblies().Any(assembly => assembly.GetName().Name == Runner);

    private static bool ContainsTests(Assembly assembly) =>
        assembly.GetCustomAttributes(true).Any(value => Implements(value, "Xunit.v3.ITestFrameworkAttribute"))
        || assembly
            .GetExportedTypes()
            .Where(type => type.IsClass && (!type.IsAbstract || type.IsSealed))
            .SelectMany(type => type.GetMethods(AnyMethod))
            .SelectMany(method => method.GetCustomAttributes(true))
            .Any(value => Implements(value, "Xunit.v3.IFactAttribute"));

    private static bool Implements(object value, string name) =>
        value.GetType().GetInterfaces().Any(type => type.FullName == name);
}
