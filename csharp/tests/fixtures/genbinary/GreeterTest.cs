using GenBinary;

public static class GreeterTest
{
    public static int Main()
    {
        return Greeter.Greet(new Name("test")) == "hello test" ? 0 : 1;
    }
}
