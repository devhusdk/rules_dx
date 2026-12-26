// Foreign C# greeting implementation: adopted without upstream changes.
using System;

namespace Greet;

public static class Greeter
{
    public static string SayHello(string name)
    {
        return "hello " + name ?? throw new ArgumentNullException(nameof(name));
    }
}
