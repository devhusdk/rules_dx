namespace GenBinary;

public static class Greeter
{
    internal static string Greet(Name name)
    {
        return "hello " + name.Value;
    }
}

internal sealed record Name(string Value);

internal static class Names
{
    internal static Name ToName(this string value)
    {
        return new Name(value);
    }
}
