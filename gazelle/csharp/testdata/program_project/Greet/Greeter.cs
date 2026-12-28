namespace Greet;

public static class Greeter
{
    public static string Hello(string name) => new Greet.Text.Line(name).Value;
}
