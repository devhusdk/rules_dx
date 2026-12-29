using Xunit;

namespace Runners;

public sealed class XunitFiltered
{
    [Fact]
    public void Passes() { }

    [Fact]
    public void Fails() => throw new System.InvalidOperationException("the filtered test ran");
}
