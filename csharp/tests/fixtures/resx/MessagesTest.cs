using Xunit;

namespace ResxFixture;

public class MessagesTests
{
    [Fact]
    public void AResxFileIsReadAtRunTime()
    {
        Assert.Equal("hello from a resource", Messages.Hello);
    }
}
