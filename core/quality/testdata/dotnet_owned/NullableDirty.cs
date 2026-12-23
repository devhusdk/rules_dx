namespace Fixtures.DotnetOwned;

internal static class NullableDirty
{
    internal static string Find(bool known)
    {
        return known ? "name" : null;
    }
}
