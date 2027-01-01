namespace Warnings;

internal static class UnusedVariable
{
    internal static int Answer()
    {
        int unused;
        return 42;
    }
}
