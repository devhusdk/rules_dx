using NUnit.Framework;

namespace Runners;

public sealed class NUnitFiltered
{
    [Test]
    public void Passes() { }

    [Test]
    public void Fails() => throw new System.InvalidOperationException("the filtered test ran");
}
