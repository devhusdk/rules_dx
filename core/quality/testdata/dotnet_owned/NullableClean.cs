namespace Fixtures.DotnetOwned;

internal static class NullableClean
{
    internal static string? Find(bool known)
    {
        return known ? "name" : null;
    }
}
