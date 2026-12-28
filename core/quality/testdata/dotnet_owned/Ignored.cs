using System.Diagnostics.CodeAnalysis;

namespace Fixtures.DotnetOwned;

public sealed class Ignored
{
#pragma warning disable CA1822 // the plugin needs it
    public string HushedByPragma(string name)
    {
        return name;
    }
#pragma warning restore CA1822

    [SuppressMessage("", "CA1822", Justification = "the plugin needs it")]
    public string HushedByAttribute(string name)
    {
        return name;
    }

    public string Reported(string name)
    {
        return name;
    }
}
