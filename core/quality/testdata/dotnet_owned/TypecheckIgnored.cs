namespace Fixtures.DotnetOwned;

internal static class TypecheckIgnored
{
    internal static void Assign()
    {
#pragma warning disable CS0219 // the plugin needs it
        int hushedValue = 1;
#pragma warning restore CS0219
        int reportedValue = 1;
    }
}
