using System;
using Xunit;

public static class GreetTestMain
{
    public static int Main()
    {
        Assert.Equal("hello world", Greet.Greeter.SayHello("world"));
        Assert.Equal(" world", Greet.Helper.Suffix());
        Console.WriteLine("PASS");
        return 0;
    }
}
