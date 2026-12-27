using NUnit.Framework;

namespace Runners;

public sealed class NUnitFailing
{
    [Test]
    public void Fails() => Assert.Fail("the test ran");
}
