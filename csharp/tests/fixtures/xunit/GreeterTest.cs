using Xunit;

namespace XunitFixture;

public class GreeterTests
{
    [Fact]
    public void GreetReturnsHelloWorld()
    {
        Assert.Equal("hello world", Greeter.Greet("world"));
    }

    [Theory]
    [InlineData("world", "hello world")]
    [InlineData("xunit", "hello xunit")]
    public void GreetGreetsByName(string name, string expected)
    {
        Assert.Equal(expected, Greeter.Greet(name));
    }
}
