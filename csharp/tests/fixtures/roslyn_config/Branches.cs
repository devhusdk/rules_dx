namespace RoslynConfig;

public enum Shade
{
    Dark = 1,
}

public static class Branches
{
    public static int Clamp(int value)
    {
        if (value < 0)
        {
            return 0;
        }
        return value > 9 ? 9 : value;
    }
}
